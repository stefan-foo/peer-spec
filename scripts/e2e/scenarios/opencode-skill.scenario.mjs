// Provider skills on the real window: with an OpenCode model, `$` lists the skill in the project's
// `.opencode/skills` folder (Codex is not involved), and a typed `$name` of it, sent without the
// list, becomes the skill's pinned selection: the posted message carries the mention, the
// transcript shows the skill's name, and the fake OpenCode answers only when its prompt holds the
// skill's captured instructions.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeOpenCode, invoke, openCodeChunk, openCodeEnd } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";
import { FIELD, fixtureSpecification, sendMessage, startDiscussion, transcriptShows } from "./conversation-steps.mjs";

export const name = "opencode-skill";
export const description =
  "An OpenCode model's `$` list shows the project's .opencode skill; a typed $name is pinned at send and its instructions reach the prompt";

const SKILL = "e2e-grill";
const INSTRUCTIONS = "Ask one hard question about the reading fixture.";
const POPUP = ".skill-popup";

export async function run(app) {
  const folder = join(app.projectDirectory, ".opencode", "skills", SKILL);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "SKILL.md"), `---\nname: ${SKILL}\ndescription: Grill the reader\n---\n${INSTRUCTIONS}\n`);
  await addFixtureProject(app);
  await installFakeOpenCode(app, {
    asDefault: true,
    rules: [{ method: "session/prompt", when: [{ pointer: "/params/prompt/0/text", contains: INSTRUCTIONS }],
      steps: [openCodeChunk("The skill's instructions arrived."), openCodeEnd] }],
    prompt: [openCodeChunk("No skill instructions in the prompt."), openCodeEnd],
  });
  // Only the fake OpenCode is needed. The person's own Codex (on by default; Claude Code is off)
  // stays out of the launch's discovery, which lasts as long as its slowest provider and holds
  // Send until it settles.
  await invoke(app.window, "save_provider_program", { provider: "codex", program: { enabled: false, executable_path: null } });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // `$` discovers OpenCode's catalog: the project skill is listed.
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await startDiscussion(window);
  await window.click(FIELD);
  await window.type("$e2e");
  await window.waitUntil("the skill list to show the project skill", async () =>
    window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${POPUP} [role=option]`)})].some((row) => row.textContent.includes(${JSON.stringify(SKILL)}))`),
  { timeout: 30_000 });
  await window.screenshot("01-skill-list");
  await window.press("Escape");
  await window.evaluate(`(() => { const field = document.querySelector(${JSON.stringify(FIELD)}); field.select(); })()`);
  await window.press("Backspace");

  // Send stays disabled while the launch's model discovery runs (the chip reads "Loading models…").
  await window.waitUntil("the model discovery to settle", () =>
    window.evaluate(`!document.body.innerText.includes("Loading models…")`), { timeout: 60_000 });

  // Typed, not chosen: the send pins it.
  await sendMessage(window, `Grill me with $${SKILL} now`);
  await transcriptShows(window, "The skill's instructions arrived.");
  const summaries = await invoke(window, "discussion_summaries", {
    specification_id: specification.id, scope: null, filter: "All", sort: "OldestCreated", cursor: null,
  });
  if (summaries.items.length !== 1) throw new StepFailure(`The specification has ${String(summaries.items.length)} discussions; expected 1.`);
  // The provisional title reads the selection as its name, not its link.
  if (summaries.items[0].title !== `Grill me with $${SKILL} now`) {
    throw new StepFailure(`The discussion is titled ${JSON.stringify(summaries.items[0].title)}.`);
  }
  const page = await invoke(window, "message_page", { conversation_id: summaries.items[0].id, after: 0 });
  const posted = page.messages.find((message) => message.body.includes("Grill me with"));
  if (posted === undefined || !posted.body.includes(`[$${SKILL}](<`) || !posted.body.includes("#peer-skill=")) {
    throw new StepFailure(`The posted message does not hold the pinned skill: ${JSON.stringify(posted?.body)}.`);
  }
  await transcriptShows(window, `$${SKILL}`);
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`02-transcript-${appearance.toLowerCase()}`);
  }
  await window.setAppearance("Light");
  const field = await window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer textarea`)})?.value ?? null`);
  if (field !== "") throw new StepFailure(`The composer kept ${JSON.stringify(field)} after sending.`);
}
