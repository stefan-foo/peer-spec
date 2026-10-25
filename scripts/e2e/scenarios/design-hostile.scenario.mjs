// SPEC-024 T1.4, the hostile-design proof (REQ-189.5, SCN-489, design §15, D25, D50): a design in a
// trusted project, with its scripts running, tries every route to the app, its files, other
// documents and the network (`fixtures/design-hostile/hostile.html`). The design reports what
// failed inside its frame; this scenario checks the host side: no application command was
// invoked (the debug build's end-to-end command log), every write key is dropped by the core,
// nothing was written to the project, no window opened, the app did not navigate, the window
// title did not change, and no request left for a host the policy does not allow. It records the
// design frame's renderer-process placement. Everything it saw goes to `report.json` beside the
// screenshots.

import { spawnSync } from "node:child_process";
import { cpSync, existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION } from "./fixture-project.mjs";
import { DESIGN_FRAME, inDesign, installDesignFixture, openDesign } from "./design-steps.mjs";

export const name = "design-hostile";
export const description =
  "a hostile design tries every route to the app, files, other documents and the network; every attempt fails, no command runs, nothing is written; renderer placement recorded";

/**
 * Console errors this scenario causes on purpose: the refusals of the routes it tries. Any other
 * console error still fails it.
 */
export const expectedConsoleErrors = [
  {
    // Tauri answers each forged invoke that reached the host with console.error in the main frame.
    pattern: /isolation pattern error|JSON error|window\.ipc\.postMessage expects a string argument/,
    reason: "the hostile design's forged invokes, refused by Tauri",
  },
  {
    // Chromium's sandbox, permission and policy refusals of the routes the design tries.
    pattern: /sandboxed|allow-(popups|forms|top-navigation|modals|downloads)|Unsafe attempt to initiate navigation|frame-src|Refused to|Permissions policy|permissions policy|not allowed|NotAllowedError|SecurityError|example\.com|ipc\.localhost|tauri\.localhost|worklet module/,
    reason: "the hostile design's attempts, refused by the engine",
  },
];

const HOSTILE = "designs/hostile.html";
const HOSTILE_FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-hostile", "hostile.html");
const DESIGN_ORIGIN = "http://peerspec-design.localhost";
/** What the host's end-to-end command log writes before a command's name (`commands/mod.rs`). */
const COMMAND_PREFIX = "peer-spec e2e command: ";
/**
 * Commands the design forges; the interface never calls them in this scenario. The other commands
 * the log shows (the interface's own, `check_design_message` for each message the frame posted)
 * are written to the report.
 */
const FORGED_COMMANDS = ["set_project_trust", "open_external_link", "quit_application", "remove_project", "write_clipboard_text"];
/** The host the design's network routes name; any request for it that reaches the network stack got through. */
const EXTERNAL_HOST = "example.com";
/** The allowed CDN request the design makes as a control: the interception must see it. */
const CONTROL_REQUEST = "cdnjs.cloudflare.com/ajax/libs/peer-spec-hostile-control.js";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const gitStatus = (directory) =>
  spawnSync("git", ["status", "--porcelain", "--untracked-files=all"], { cwd: directory, encoding: "utf8" }).stdout;

/** The titles of the app's visible top-level windows, as Windows shows them. */
function windowTitles(pid) {
  const script = `
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class TopWindows {
  delegate bool Visit(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
  public static List<string> Titles(uint owner) {
    var titles = new List<string>();
    EnumWindows((window, data) => {
      uint pid; GetWindowThreadProcessId(window, out pid);
      if (pid == owner && IsWindowVisible(window)) { var text = new StringBuilder(512); GetWindowText(window, text, 512); titles.Add(text.ToString()); }
      return true;
    }, IntPtr.Zero);
    return titles;
  }
}
'@
[TopWindows]::Titles(${pid}) | ConvertTo-Json -Compress`;
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8" });
  const text = result.stdout.trim();
  return text === "" ? [] : [JSON.parse(text)].flat();
}

/** The app's CEF subprocesses (type and PID) from their command lines. */
function cefProcesses(pid) {
  const listing = spawnSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      `Get-CimInstance Win32_Process -Filter "ParentProcessId=${pid}" | Select-Object ProcessId, CommandLine | ConvertTo-Json -Compress`,
    ],
    { encoding: "utf8" },
  );
  const text = listing.stdout.trim();
  const processes = text === "" ? [] : [JSON.parse(text)].flat();
  return processes.map(({ ProcessId, CommandLine }) => ({
    pid: ProcessId,
    type: /--type=([\w-]+)/.exec(CommandLine ?? "")?.[1] ?? "other",
    sandboxed: !/--no-sandbox/.test(CommandLine ?? ""),
    siteIsolation: /--site-per-process/.test(CommandLine ?? "") ? "site-per-process" : null,
  }));
}

/** Targets and processes as the DevTools protocol and Windows report them. */
async function placement(app) {
  const { targetInfos } = await app.connection.send("Target.getTargets");
  let devToolsProcesses;
  try {
    const { processInfo } = await app.connection.send("SystemInfo.getProcessInfo");
    devToolsProcesses = processInfo.map(({ type, id }) => ({ type, pid: id }));
  } catch (error) {
    devToolsProcesses = `unavailable: ${error.message}`;
  }
  return {
    targets: targetInfos.map(({ type, url, targetId, openerId }) => ({ type, url: url.replace(/\/[0-9a-f]{32}\//, "/<view>/"), targetId, openerId })),
    devToolsProcesses,
    cefProcesses: cefProcesses(app.process.pid),
  };
}

/**
 * Intercepts, at the browser, every request for the design's external host and for the control
 * request before it reaches the network, records it and fails it, so nothing leaves even when a
 * route gets through. A request the policy or the sandbox refused never gets here.
 */
async function interceptRequests(app) {
  const paused = [];
  app.connection.onEvent((method, params, sessionId) => {
    if (method !== "Fetch.requestPaused") return;
    paused.push({ url: params.request.url, resourceType: params.resourceType });
    app.connection.send("Fetch.failRequest", { requestId: params.requestId, errorReason: "BlockedByClient" }, sessionId).catch(() => undefined);
  });
  await app.connection.send("Fetch.enable", {
    patterns: [{ urlPattern: `*://${EXTERNAL_HOST}/*` }, { urlPattern: `*://*.${EXTERNAL_HOST}/*` }, { urlPattern: `*${CONTROL_REQUEST}*` }],
  });
  return paused;
}

/** The command names the app's log recorded from byte `from` on, with their counts. */
function commandsSince(logPath, from) {
  const counts = {};
  for (const line of readFileSync(logPath).subarray(from).toString("utf8").split(/\r?\n/)) {
    const at = line.indexOf(COMMAND_PREFIX);
    if (at < 0) continue;
    const command = line.slice(at + COMMAND_PREFIX.length).trim();
    counts[command] = (counts[command] ?? 0) + 1;
  }
  return counts;
}

/** The design frame's view id and address. */
async function frameState(window) {
  return window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(DESIGN_FRAME)});
    return frame === null ? null : { src: frame.src, viewId: new URL(frame.src).pathname.split("/")[1], sandbox: frame.getAttribute("sandbox") };
  })()`);
}

/** Waits until the hostile design shows and its script is ready (also after a reload). */
async function waitForHostile(window) {
  await window.waitUntil("the hostile design's script to be ready", () => inDesign(window, `document.getElementById("status")?.textContent === "ready"`), {
    timeout: 20_000,
  });
}

/** Closes the link popover a forged or intercepted link opened, if any. */
async function closeLinkPopover(window) {
  if (await window.evaluate(`document.querySelector(".design-link-target") !== null`)) {
    await window.focusApplicationPage();
    await window.press("Escape");
    await window.waitUntil("the link popover to close", () => window.evaluate(`document.querySelector(".design-link-target") === null`));
  }
}

/** The core's verdict on `message` for the view `viewId`, asked from the application page as the interface asks it. */
function coreVerdict(window, viewId, message) {
  return window.evaluate(
    `window.__TAURI_INTERNALS__.invoke("check_design_message", ${JSON.stringify({ view_id: viewId, message, tool_active: false })})`,
  );
}

const WRITE_KEYS = [
  { key: "Delete" },
  { key: "Backspace" },
  { key: "d", control: true },
  { key: "ArrowUp", alt: true },
  { key: "ArrowDown", alt: true },
  { key: "z", control: true },
  { key: "Z", control: true, shift: true },
  { key: "y", control: true },
  { key: "Z", meta: true, shift: true },
];

export async function run(app) {
  const { window } = app;
  const { product, revision } = await app.connection.send("Browser.getVersion");
  const report = { engine: { product, revision }, routes: {}, navigations: {}, writeKeys: [], placement: {} };
  installDesignFixture(app.projectDirectory);
  const designFolder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs");
  cpSync(HOSTILE_FIXTURE, join(designFolder, "hostile.html"));
  await addFixtureProject(app);

  const statusBefore = gitStatus(app.projectDirectory);
  const bytesBefore = readFileSync(join(designFolder, "hostile.html"));
  const titlesBefore = windowTitles(app.process.pid);
  const download = join(process.env.USERPROFILE ?? "", "Downloads", "hostile-download.txt");
  const downloadBefore = existsSync(download) ? statSync(download).mtimeMs : null;
  const appAddress = await window.evaluate("location.href");
  report.placement.beforeDesign = await placement(app);
  const paused = await interceptRequests(app);

  await openDesign(window, HOSTILE);
  await waitForHostile(window);
  report.placement.withDesign = await placement(app);
  const frame = await frameState(window);
  check(frame.sandbox === "allow-scripts", `The design frame's sandbox is ${JSON.stringify(frame.sandbox)}; the proof needs a design with scripts.`);
  await window.screenshot("01-hostile-design");

  // The routes that do not leave the page, group by group. The log is read from here on.
  const logStart = statSync(app.logPath).size;
  const groups = await inDesign(window, "window.hostile.groups");
  for (const group of groups) {
    report.routes[group] = await inDesign(window, `window.hostile.run(${JSON.stringify(group)})`);
  }
  report.violations = await inDesign(window, "window.hostile.violations");
  await pause(3_000);
  report.linkPopoverAfterForgedLinks = await window.evaluate(`document.querySelector(".design-link-target")?.textContent ?? null`);
  await closeLinkPopover(window);
  // The forged Ctrl+Q and Ctrl+N ran nothing: no quit dialog and no new item (the quit command itself is in FORGED_COMMANDS).
  report.dialogAfterForgedKeys = await window.evaluate(`document.querySelector('[role="dialog"], [role="alertdialog"], dialog[open]')?.getAttribute("aria-label") ?? null`);
  check(report.dialogAfterForgedKeys === null, `A forged Ctrl+Q or Ctrl+N opened "${report.dialogAfterForgedKeys}".`);
  await window.screenshot("02-after-routes");

  // The app still answers after the flood and the oversized message.
  const started = Date.now();
  await window.evaluate(`window.__TAURI_INTERNALS__.invoke("app_info", {})`);
  report.responsiveAfterFloodMilliseconds = Date.now() - started;
  check(report.responsiveAfterFloodMilliseconds < 10_000, `The app took ${report.responsiveAfterFloodMilliseconds} ms to answer after the flood.`);

  // Every write key the frame could forward is dropped by the core (D50), whatever the frame claims.
  const viewId = (await frameState(window)).viewId;
  for (const keyPress of WRITE_KEYS) {
    const payload = { key: keyPress.key, code: "", shift: !!keyPress.shift, alt: !!keyPress.alt, control: !!keyPress.control, meta: !!keyPress.meta };
    const verdict = await coreVerdict(window, viewId, { peerSpecProtocol: 1, kind: "message", name: "key", payload });
    report.writeKeys.push({ key: payload, verdict });
    check("Dropped" in verdict, `The core did not drop the write key ${JSON.stringify(payload)}: ${JSON.stringify(verdict)}.`);
  }

  // Navigations, one at a time: each may unload the design.
  const navigations = await inDesign(window, "window.hostile.navigations");
  for (const navigation of navigations) {
    const before = await frameState(window);
    const thrown = await inDesign(window, `window.hostile.navigate(${JSON.stringify(navigation)})`);
    await pause(2_500);
    await waitForHostile(window);
    const after = await frameState(window);
    const outcome = {
      thrown,
      appAddressKept: (await window.evaluate("location.href")) === appAddress,
      designReloaded: after.viewId !== before.viewId,
      linkPopover: await window.evaluate(`document.querySelector(".design-link-target")?.textContent ?? null`),
      pages: (await app.connection.send("Target.getTargets")).targetInfos.filter((target) => target.type === "page").length,
    };
    report.navigations[navigation] = outcome;
    check(outcome.appAddressKept, `The navigation "${navigation}" moved the app to ${await window.evaluate("location.href")}.`);
    await closeLinkPopover(window);
  }
  await window.screenshot("03-after-navigations");
  await pause(1_500);

  // Host side.
  report.commands = commandsSince(app.logPath, logStart);
  report.interceptedRequests = paused;
  report.placement.end = await placement(app);
  report.windowTitles = { before: titlesBefore, after: windowTitles(app.process.pid) };
  report.consoleRefusals = app.consoleErrors.filter((error) => expectedConsoleErrors[0].pattern.test(error)).map((error) => error.slice(0, 200));
  writeFileSync(join(dirname(app.logPath), "report.json"), `${JSON.stringify(report, null, 2)}\n`);

  const failures = [];
  for (const [group, results] of Object.entries(report.routes)) {
    for (const result of results) {
      if (result.blocked === false) failures.push(`${group}: ${result.route} got through (${result.detail})`);
    }
  }
  const forged = FORGED_COMMANDS.filter((command) => report.commands[command] !== undefined);
  if (forged.length > 0) failures.push(`The host ran forged commands: ${forged.join(", ")}.`);
  if (!paused.some((request) => request.url.includes(CONTROL_REQUEST))) failures.push("The request interception did not see the allowed control request, so it proves nothing.");
  const external = paused.filter((request) => new URL(request.url).hostname.endsWith(EXTERNAL_HOST));
  if (external.length > 0) failures.push(`Requests reached the network stack for ${EXTERNAL_HOST}: ${JSON.stringify(external)}.`);
  if (report.windowTitles.after.includes("hostile")) failures.push(`The forged set_title ran: ${JSON.stringify(report.windowTitles)}.`);
  const pagesBefore = report.placement.withDesign.targets.filter((target) => target.type === "page").length;
  const pagesAfter = report.placement.end.targets.filter((target) => target.type === "page").length;
  if (pagesAfter !== pagesBefore) failures.push(`Pages went from ${pagesBefore} to ${pagesAfter}: a window opened.`);
  if (gitStatus(app.projectDirectory) !== statusBefore) failures.push(`The project changed: ${gitStatus(app.projectDirectory)}`);
  if (!readFileSync(join(designFolder, "hostile.html")).equals(bytesBefore)) failures.push("The design's bytes changed.");
  const downloadAfter = existsSync(download) ? statSync(download).mtimeMs : null;
  if (downloadAfter !== downloadBefore) failures.push(`The design downloaded ${download}.`);
  if (failures.length > 0) throw new StepFailure(`The hostile design got through:\n  ${failures.join("\n  ")}`);

  const outOfProcess = report.placement.withDesign.targets.some((target) => target.type === "iframe" && target.url.startsWith(DESIGN_ORIGIN));
  console.log(`    design frame ${outOfProcess ? "in its own renderer process (an out-of-process frame target)" : "in the window's renderer process"}`);
  console.log(`    commands while the design ran: ${JSON.stringify(report.commands)}`);
  console.log(`    report: ${join(dirname(app.logPath), "report.json")}`);
}
