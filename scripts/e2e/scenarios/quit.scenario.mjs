// Quit while the launch's model discovery waits on a provider that does not answer: closing the
// workbench cancels the discovery, its transport ends the provider, and the app exits promptly.

import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { targetDirectory } from "../app.mjs";
import { StepFailure } from "../window.mjs";

export const name = "quit";
export const description =
  "quit a relaunched app while its launch model discovery waits on a scripted provider that does not answer";

/** Well under the harness's own 20 s quit limit: the core's close bound is 10 s. */
const QUIT_LIMIT_MS = 12_000;

const invoke = (window, command, args = {}) => window.evaluate(
  `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`,
);

/**
 * Model listing answers only while `answer` exists; otherwise it waits until stdin closes. Like a
 * real Codex it first starts a descendant that keeps its output open, so ending the provider
 * means ending its process tree, not only closing its input.
 */
function providerScript(answer, log) {
  return {
    log,
    rules: [{ method: "model/list", steps: [{ hold_stdout: { seconds: 600 } }, { wait_file: answer }, { respond: { data: [{
      model: "fixture", displayName: "Fixture", description: "", supportedReasoningEfforts: [{ reasoningEffort: "high" }],
      defaultReasoningEffort: "high", hidden: false,
    }], nextCursor: null } }] }],
  };
}

const modelListRequests = (log) =>
  existsSync(log) ? readFileSync(log, "utf8").split(/\r?\n/).filter((line) => line === "request model/list").length : 0;

export async function run(app) {
  const fake = process.env.PEER_SPEC_E2E_FAKE_CODEX ?? join(targetDirectory(), "debug", "fake-codex.exe");
  if (!existsSync(fake)) throw new Error("Build the repository's fake-codex binary first or set PEER_SPEC_E2E_FAKE_CODEX; this scenario never uses a real provider.");
  const executable = join(app.runDirectory, "provider.exe");
  const answer = join(app.runDirectory, "answer-model-list");
  const log = join(app.runDirectory, "provider.log");
  copyFileSync(fake, executable);
  writeFileSync(join(app.runDirectory, "provider.json"), JSON.stringify(providerScript(answer, log)));

  // Saving the provider runs a discovery of its own, which this one answers.
  writeFileSync(answer, "");
  await app.window.waitForText("No projects", { timeout: 20_000 });
  await invoke(app.window, "save_provider_program", { provider: "codex", program: { enabled: true, executable_path: executable } });
  for (const name of ["mcp_servers_enabled", "plugins_enabled", "skills_enabled"]) {
    await invoke(app.window, "save_session_switch", { switch: name, enabled: false });
  }
  await invoke(app.window, "configure_agent", { defaults: {
    model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high" } });
  const answered = modelListRequests(log);

  // The next launch discovers with the saved provider, which now never lists its models.
  rmSync(answer);
  await app.restart();
  await app.window.waitForText("No projects", { timeout: 20_000 });
  await app.window.waitUntil("the launch discovery to ask the provider for its models", () => modelListRequests(log) > answered, { timeout: 20_000 });

  const started = Date.now();
  // The discovery is the work being tested: do not wait for the app to settle first.
  await app.quit({ settle: false });
  const elapsed = Date.now() - started;
  console.log(`    quit during the launch discovery: ${elapsed} ms`);
  if (elapsed > QUIT_LIMIT_MS) {
    throw new StepFailure(`Quitting during the launch discovery took ${elapsed} ms; expected under ${QUIT_LIMIT_MS} ms.`);
  }
}
