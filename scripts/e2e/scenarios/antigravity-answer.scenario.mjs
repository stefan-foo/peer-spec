import { copyFileSync, existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";

import { targetDirectory } from "../app.mjs";
import { StepFailure } from "../window.mjs";
import { pickFiles, pngBytes, tiles, writeFiles } from "./attachment-steps.mjs";
import { fixtureSpecification, sendMessage, startDiscussion, transcriptShows } from "./conversation-steps.mjs";
import { invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, setRecipient, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "antigravity-answer";
// The scripted account has no credentials, including when the developer uses Google locally.
export const launchEnvironment = () => ({ GEMINI_API_KEY: "" });
export const description = "Pick a Gemini model in the ordinary composer and receive an answer through the dedicated, tool-free Antigravity connection";

const MODELS = [
  { value: "gemini-fixture-fast", name: "Gemini Fixture Fast" },
  { value: "gemini-fixture-pro", name: "Gemini Fixture Pro" },
];
const QUESTION = "Explain the retry rule in this specification.";
const ANSWER = "The retry rule is documented in the reading fixture.";
const SESSION = "antigravity-fixture-session";
const thinking = { id: "thinking", type: "select", category: "thought_level", currentValue: "high", options: [{ value: "low", name: "Low" }, { value: "high", name: "High" }] };

async function installFixture(app) {
  const fake = process.env.PEER_SPEC_E2E_FAKE_CODEX ?? join(targetDirectory(), "debug", "fake-codex.exe");
  if (!existsSync(fake)) throw new StepFailure("Build the repository's fake-codex before running the Antigravity scenario.");
  const executable = join(app.runDirectory, "agy.exe");
  const requests = join(app.runDirectory, "agy-requests.jsonl");
  copyFileSync(fake, executable);
  const catalog = {
    sessionId: SESSION,
    configOptions: [{ id: "model", type: "select", currentValue: MODELS[0].value, options: [{ group: "google", name: "Google", options: MODELS }] }],
  };
  writeFileSync(join(app.runDirectory, "agy.json"), JSON.stringify({
    version: "1.5.14", requests,
    rules: [
      { method: "initialize", steps: [{ respond: { protocolVersion: 1, agentInfo: { name: "Antigravity ACP Server", version: "1.5.14" }, agentCapabilities: { loadSession: true, promptCapabilities: { image: true } } } }] },
      { method: "session/new", steps: [{ respond: catalog }] },
      { method: "session/set_config_option", when: [{ pointer: "/params/configId", equals: "model" }], steps: [{ respond: { configOptions: [{ id: "model", currentValue: "${/params/value}" }, thinking] } }] },
      { method: "session/set_config_option", when: [{ pointer: "/params/configId", equals: "thinking" }], steps: [{ respond: { configOptions: [{ ...thinking, currentValue: "${/params/value}" }] } }] },
      { method: "session/prompt", steps: [
        { emit: { method: "session/update", params: { sessionId: SESSION, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: ANSWER } } } } },
        { respond: { stopReason: "end_turn" } },
      ] },
    ],
  }));
  await invoke(app.window, "save_provider_program", { provider: "antigravity", program: { enabled: true, executable_path: executable } });
  await invoke(app.window, "configure_agent", { defaults: { model: { provider: "antigravity", model_id: MODELS[0].value }, reasoning_effort: "high" } });
  return () => readFileSync(requests, "utf8").trim().split(/\r?\n/).map((line) => JSON.parse(line));
}

export async function run(app) {
  await addFixtureProject(app);
  for (const provider of ["codex", "claude", "opencode"]) {
    await invoke(app.window, "save_provider_program", { provider, program: { enabled: false, executable_path: null } });
  }
  const requests = await installFixture(app);
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  const file = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md");
  const original = readFileSync(file);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await startDiscussion(window);
  await setRecipient(window, PANEL_THREAD, "own_agent");
  const picked = writeFiles(join(app.runDirectory, "picked-private-source"), { "retry-diagram.png": pngBytes(48, 32, 1) });
  const attachment = picked["retry-diagram.png"];
  await pickFiles(app, [attachment]);
  await window.waitUntil("the image attachment to finish importing", async () =>
    (await tiles(window)).some((tile) => tile.label?.includes("retry-diagram.png") && !tile.busy && tile.loaded === true));
  await window.click(`${PANEL_THREAD} .composer-options .composer-chip`);
  await window.clickByName(MODELS[1].name, { role: "menuitemradio" });
  await window.press("Escape");

  await sendMessage(window, QUESTION);
  await transcriptShows(window, ANSWER);
  const page = await invoke(window, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure("Expected exactly one specification discussion.");
  const snapshot = await invoke(window, "conversation_snapshot", { conversation_id: page.items[0].id });
  const run = await invoke(window, "agent_run", { run_id: snapshot.latest_run_id });
  if (run.status !== "Completed" || run.requested_model.provider !== "antigravity" || run.requested_model.model_id !== MODELS[1].value) {
    throw new StepFailure("The ordinary send did not complete with the selected Antigravity model.");
  }
  const proposal = await invoke(window, "agent_run_proposal", { run_id: run.run_id });
  const changeControl = `${PANEL_THREAD} :is(.change-card, .proposal-card, button[title="Undo the changes this made"])`;
  if (proposal !== null || !original.equals(readFileSync(file)) || await window.evaluate(`!!document.querySelector(${JSON.stringify(changeControl)})`)) {
    throw new StepFailure("An Antigravity answer changed the specification or offered an edit to Undo.");
  }
  const frames = requests();
  const sessions = frames.filter((frame) => frame.method === "session/new");
  const prompts = frames.filter((frame) => frame.method === "session/prompt");
  if (prompts.length !== 1 || sessions.length === 0) {
    throw new StepFailure("Expected one prompt through the scripted Antigravity connection.");
  }
  const blocks = prompts[0].params.prompt;
  const text = blocks.filter((block) => block.type === "text").map((block) => block.text).join("\n");
  const images = blocks.filter((block) => block.type === "image");
  if (!text.includes(QUESTION) || !text.includes("You have no file, command, plugin, or web tools.") ||
      images.length !== 1 || !images[0].mimeType.startsWith("image/") || !images[0].data?.length) {
    throw new StepFailure("The provider did not receive the question, answer-only instructions and inline image.");
  }
  const normalize = (value) => value.replaceAll("\\", "/").toLowerCase();
  const wireText = normalize(text);
  if ([app.projectDirectory, app.runDirectory, app.dataDirectory, attachment].some((path) => wireText.includes(normalize(path))) ||
      /file:\/\/|(?:^|\/)attachments\/|specification \(direct writes|project \(direct writes|make requested changes directly/i.test(wireText) ||
      blocks.some((block) => !["text", "image"].includes(block.type) || "uri" in block || "path" in block)) {
    throw new StepFailure("The Antigravity prompt exposed a local path or direct-write instructions.");
  }
  const data = realpathSync.native(app.dataDirectory);
  for (const { params } of sessions) {
    const cwd = realpathSync.native(params.cwd);
    const privateWorkspaces = ["google", "api-key"].map((account) => join("antigravity", account, "workspace"));
    if (!privateWorkspaces.includes(relative(data, cwd)) || readdirSync(cwd).length !== 0 || !Array.isArray(params.mcpServers) || params.mcpServers.length !== 0) {
      throw new StepFailure("An Antigravity session received a populated or unexpected working directory or an MCP server.");
    }
  }
}
