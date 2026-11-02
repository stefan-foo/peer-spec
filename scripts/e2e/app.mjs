// App lifecycle for the end-to-end harness: a disposable run directory with a fixture project,
// the debug app started with the test-only DevTools port, the main window's target, and a clean
// quit through the app's own Ctrl+Q flow.

import { spawn, spawnSync } from "node:child_process";
import { cpSync, createWriteStream, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { CdpConnection, fetchJson } from "./cdp.mjs";
import { AppWindow, StepFailure } from "./window.mjs";

const HARNESS_DIRECTORY = dirname(fileURLToPath(import.meta.url));
export const REPOSITORY = resolve(HARNESS_DIRECTORY, "..", "..");
const FIXTURE_PROJECT = join(HARNESS_DIRECTORY, "fixtures", "reading-project");
/** The variable the debug host reads to open the DevTools port (`web_engine.rs`). */
const CDP_PORT_VARIABLE = "PEER_SPEC_E2E_CDP_PORT";
/**
 * The variable that keeps production painting with the DevTools port (`web_engine.rs`): the debug
 * host then drops its always-visible switches, so a covered or minimised window may stop painting.
 */
const PRODUCTION_PAINTING_VARIABLE = "PEER_SPEC_E2E_PRODUCTION_PAINTING";
const LAUNCH_TIMEOUT_MS = 60_000;
const QUIT_TIMEOUT_MS = 20_000;
/** How long `quit` waits for the app to report no background operation before it quits anyway. */
const SETTLE_TIMEOUT_MS = 30_000;
/** How long the app may take to exit after its windows are asked to close, before it is killed. */
const CLOSE_TIMEOUT_MS = 5_000;

/** The Cargo target the debug builds are in: `PEER_SPEC_TARGET_DIR` (a parallel worktree's own), else the shared one. */
export function targetDirectory() {
  return process.env.PEER_SPEC_TARGET_DIR ?? join(process.env.LOCALAPPDATA, "peerspec-target");
}

/** The debug executable: `PEER_SPEC_E2E_APP`, or the Cargo target's debug build. */
function appExecutable() {
  const configured = process.env.PEER_SPEC_E2E_APP;
  if (configured) return configured;
  if (!process.env.LOCALAPPDATA) throw new StepFailure("LOCALAPPDATA is not set; the harness runs on Windows.");
  return join(targetDirectory(), "debug", "peer-spec-desktop.exe");
}

/** A TCP port that is free on 127.0.0.1 right now. */
function freePort() {
  return new Promise((resolvePort, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolvePort(port));
    });
  });
}

/** Resolves true once `child` has exited, or false after `timeoutMs`. */
function exitWithin(child, timeoutMs) {
  if (child.exitCode !== null || child.signalCode !== null) return Promise.resolve(true);
  return new Promise((resolveExit) => {
    const timer = setTimeout(() => resolveExit(false), timeoutMs);
    child.once("exit", () => {
      clearTimeout(timer);
      resolveExit(true);
    });
  });
}

/**
 * Ends an app that did not quit through its own flow: first asks its windows to close
 * (`taskkill` without `/F` posts WM_CLOSE) and waits up to CLOSE_TIMEOUT_MS, then ends its process
 * tree. A Git process the app was starting when it was killed is not part of that tree any more,
 * so any `git.exe` left running for this run's data directory is ended too. Returns what was
 * done, for the failure message.
 */
async function endApp(child, dataDirectory) {
  spawnSync("taskkill", ["/PID", String(child.pid)]);
  if (await exitWithin(child, CLOSE_TIMEOUT_MS)) return "it exited once its windows were asked to close";
  spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  await exitWithin(child, CLOSE_TIMEOUT_MS);
  const leftovers = endLeftoverGit(dataDirectory);
  return leftovers.length === 0
    ? "its process tree was ended"
    : `its process tree was ended, and Git processes it left for this run were ended: ${leftovers.join(", ")}`;
}

/**
 * Ends every `git.exe` whose command line names exactly this run's hooks folder: the app passes
 * `-c core.hooksPath=<data directory>\empty-git-hooks` to every Git it starts, and each run has
 * its own data directory, so no other Git matches. Returns the ended PIDs.
 */
function endLeftoverGit(dataDirectory) {
  const option = `core.hooksPath=${join(dataDirectory, "empty-git-hooks")}`;
  const listing = spawnSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "Get-CimInstance Win32_Process -Filter \"Name='git.exe'\" | Select-Object ProcessId, CommandLine | ConvertTo-Json -Compress",
    ],
    { encoding: "utf8" },
  );
  if (listing.status !== 0) throw new StepFailure(`Listing Git processes failed: ${listing.stderr.trim()}`);
  const text = listing.stdout.trim();
  const processes = text === "" ? [] : [JSON.parse(text)].flat();
  const ended = [];
  for (const { ProcessId: pid, CommandLine: commandLine } of processes) {
    // The option must end at a separator, so a run directory that prefixes another never matches.
    const at = commandLine?.indexOf(option) ?? -1;
    const next = at < 0 ? undefined : commandLine[at + option.length];
    if (at < 0 || (next !== undefined && next !== " " && next !== '"')) continue;
    spawnSync("taskkill", ["/PID", String(pid), "/F"]);
    ended.push(pid);
  }
  return ended;
}

/**
 * Runs Git in `directory` and returns its trimmed output. Commits use a disposable identity and are
 * unsigned, set for this command only, so no configuration changes.
 */
export function git(directory, ...args) {
  const result = spawnSync(
    "git",
    ["-c", "user.name=Peer Spec E2E", "-c", "user.email=e2e@peer-spec.invalid", "-c", "commit.gpgsign=false", ...args],
    { cwd: directory, encoding: "utf8" },
  );
  if (result.status !== 0) throw new StepFailure(`git ${args.join(" ")} failed: ${result.stderr.trim()}`);
  return result.stdout.trim();
}

/**
 * Copies the fixture project into `directory` and commits it, so the project is a Git repository
 * as a real one is. The repository is disposable.
 */
function createFixtureProject(directory) {
  cpSync(FIXTURE_PROJECT, directory, { recursive: true });
  git(directory, "init", "--quiet", "--initial-branch=main");
  git(directory, "add", "--all");
  git(directory, "commit", "--quiet", "-m", "Add the reading fixture");
}

/**
 * A launched app: its process, DevTools connection and main window (replaced by `restart`), and
 * the run directory whose data directory and fixture project survive a restart.
 */
export class LaunchedApp {
  #session;
  #run;
  /** Errors the windows of earlier launches (before `restart`) reported. */
  #earlierConsoleErrors = [];

  constructor(session, run) {
    this.#session = session;
    this.#run = run;
  }

  get process() {
    return this.#session.process;
  }

  get connection() {
    return this.#session.connection;
  }

  get window() {
    return this.#session.window;
  }

  get runDirectory() {
    return this.#run.runDirectory;
  }

  get projectDirectory() {
    return this.#run.projectDirectory;
  }

  get logPath() {
    return this.#run.logPath;
  }

  /** Errors every window of this run reported, earlier launches included. */
  get consoleErrors() {
    return [...this.#earlierConsoleErrors, ...this.window.consoleErrors];
  }

  /**
   * Quits through the app's own quit flow (Ctrl+Q) and waits for the process to exit. When it does
   * not exit in time the app is ended (`endApp`: its windows are asked to close, then its process
   * tree is killed) and a failure is thrown, because an app that does not quit is a defect the
   * scenario must report.
   *
   * Quitting while a background operation runs (a sign-in read, a limits refresh, a model
   * discovery) asks the person to confirm, so the app would wait for an answer. Unless `settle` is
   * false, the quit first waits (bounded by `SETTLE_TIMEOUT_MS`) until `prepare_shutdown` reports
   * the app idle. A scenario that tests quitting during work passes `{ settle: false }`.
   */
  async quit({ settle = true } = {}) {
    const { process: child, connection, window } = this.#session;
    // A scenario that quit itself (to time it) leaves nothing to quit.
    if (child.exitCode !== null) return;
    if (settle) await this.#waitUntilIdle(window);
    const exited = new Promise((resolveExit) => {
      if (child.exitCode !== null) resolveExit(true);
      else child.once("exit", () => resolveExit(true));
    });
    try {
      await window.focusApplicationPage();
      await window.press("q", { ctrl: true });
    } catch {
      // The connection may close while the app quits; the exit below is what counts.
    }
    const quitInTime = await Promise.race([
      exited,
      new Promise((resolveTimeout) => setTimeout(() => resolveTimeout(false), QUIT_TIMEOUT_MS)),
    ]);
    connection.close();
    if (!quitInTime) {
      const ended = await endApp(child, this.#run.dataDirectory);
      throw new StepFailure(`The app did not exit within ${QUIT_TIMEOUT_MS} ms of Ctrl+Q; ${ended}.`);
    }
  }

  /** Waits until the app reports no background operation; gives up quietly after the bound. */
  async #waitUntilIdle(window) {
    try {
      await window.waitUntil(
        "no background operation to run",
        async () => (await window.evaluate(`window.__TAURI_INTERNALS__.invoke("prepare_shutdown", {})`)).idle === true,
        { timeout: SETTLE_TIMEOUT_MS },
      );
    } catch {
      // Still busy (or the window is gone): quit anyway; the exit check below reports a real hang.
    }
  }

  /**
   * Quits and starts the app again on the same data directory, as a person reopening it: the
   * catalog persists, the window state (selection, open panes) starts over.
   */
  async restart() {
    await this.quit();
    this.#earlierConsoleErrors.push(...this.window.consoleErrors);
    this.#session = await startApp(this.#run);
  }

  /** Removes the run directory (data directory and fixture project). */
  removeRunDirectory() {
    rmSync(this.runDirectory, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
  }
}

/**
 * Starts the debug app for `scenario` with a fresh data directory and fixture project under
 * %LOCALAPPDATA%\peerspec-e2e (outside the repository), waits for its main
 * window's DevTools target and attaches to it. Screenshots go to `outputDirectory`.
 * `productionPainting` starts it (and every restart) with `PEER_SPEC_E2E_PRODUCTION_PAINTING=1`,
 * for checks of what a hidden or covered window paints; `PEER_SPEC_E2E_PRODUCTION_PAINTING=1` in
 * the harness's own environment does the same for every scenario. `environment` adds variables to
 * the app's environment for every launch of the run (the update feed of the updates scenario).
 */
export async function launchApp(scenario, outputDirectory, { productionPainting = false, environment = {} } = {}) {
  const executable = appExecutable();
  if (!existsSync(executable)) {
    throw new StepFailure(`${executable} does not exist. Build it first: pwsh scripts/run-desktop.ps1 -BuildOnly (see scripts/e2e/README.md).`);
  }
  const runDirectory = join(process.env.LOCALAPPDATA, "peerspec-e2e", `${scenario}-${Date.now()}`);
  const dataDirectory = join(runDirectory, "data");
  const projectDirectory = join(runDirectory, "project");
  mkdirSync(dataDirectory, { recursive: true });
  createFixtureProject(projectDirectory);
  mkdirSync(outputDirectory, { recursive: true });
  const logPath = join(outputDirectory, "app.log");
  const run = { executable, runDirectory, dataDirectory, projectDirectory, outputDirectory, logPath, productionPainting, environment };
  return new LaunchedApp(await startApp(run), run);
}

/** Starts the app process of `run`, appending to its log, and attaches to its main window. */
async function startApp({ executable, dataDirectory, outputDirectory, logPath, productionPainting, environment }) {
  const log = createWriteStream(logPath, { flags: "a" });
  const port = await freePort();
  const env = { ...process.env, ...environment, [CDP_PORT_VARIABLE]: String(port) };
  if (productionPainting) env[PRODUCTION_PAINTING_VARIABLE] = "1";
  const child = spawn(executable, ["--data-directory", dataDirectory], {
    cwd: dirname(executable),
    env,
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: false,
  });
  child.stdout.pipe(log);
  child.stderr.pipe(log);

  let connection = null;
  try {
    const target = await waitForMainWindowTarget(child, port, logPath);
    connection = await CdpConnection.connect(port);
    const window = await AppWindow.attach(connection, target.id, outputDirectory);
    // A hidden page paints no frames, so input and screenshots would wait for one. The debug host
    // keeps the window visible to Chromium for the harness (`web_engine.rs`) unless production
    // painting was asked for; the window starts shown either way, so say so if it is not.
    await window.waitUntil(
      "the window's page to be visible (a hidden page paints no frames; is the executable older than the host's always-visible switches?)",
      () => window.evaluate(`document.visibilityState === "visible"`),
    );
    // Input sent before the interface's script mounted reaches no handler: a Ctrl+Q then is lost.
    await window.waitUntil("the interface to mount", () => window.evaluate(`document.querySelector(".startup-gate") !== null`), { timeout: 30_000 });
    return { process: child, connection, window };
  } catch (error) {
    // No scenario can quit an app it never reached; end the app this launch started.
    connection?.close();
    if (child.exitCode === null) await endApp(child, dataDirectory);
    throw error;
  }
}

/**
 * Waits for the main window's page target: the packaged interface without a window route query, and
 * not the look-again pass's capture page (`design-capture.html`), which is another window's.
 */
async function waitForMainWindowTarget(child, port, logPath) {
  const deadline = Date.now() + LAUNCH_TIMEOUT_MS;
  for (;;) {
    if (child.exitCode !== null) {
      throw new StepFailure(`The app exited with code ${child.exitCode} before its window appeared. Log: ${logTail(logPath)}`);
    }
    try {
      const targets = await fetchJson(port, "/json/list");
      const main = targets.find((target) => target.type === "page" && /^http:\/\/tauri\.localhost\/[^?]*$/.test(target.url) && !target.url.endsWith("/design-capture.html"));
      if (main !== undefined) return main;
    } catch {
      // The DevTools server is not listening yet.
    }
    if (Date.now() > deadline) {
      throw new StepFailure(`No main window target on 127.0.0.1:${port} after ${LAUNCH_TIMEOUT_MS} ms. Log: ${logTail(logPath)}`);
    }
    await new Promise((resolveDelay) => setTimeout(resolveDelay, 250));
  }
}

function logTail(logPath) {
  try {
    return readFileSync(logPath, "utf8").split(/\r?\n/).slice(-15).join("\n");
  } catch {
    return "(no log)";
  }
}
