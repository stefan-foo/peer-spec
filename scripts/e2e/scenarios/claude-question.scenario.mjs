// SPEC-026 D5 (SCN-421, REQ-151.1) on the real window: the fake Claude Code calls AskUserQuestion
// and the discussion shows the same question form as for Codex, with the question and its options.
// Answering sends the answer back to the held turn (checked in the requests the fake logged), the
// turn continues and its answer arrives. Needs fake-claude.exe.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { CLAUDE_CHOICE, ask, installFakeClaude, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "claude-question";
export const description =
  "Claude Code's AskUserQuestion appears in the discussion's question form; the answer reaches the held turn and the turn finishes";

const QUESTION = "Which of the two retry rules should stay?";
const FORM = `${PANEL_THREAD} .agent-question`;

export async function run(app) {
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "claude-requests.jsonl");
  // The launch discovers Codex too; a fake keeps the real program out of the run.
  await installFakeProvider(app, "A short answer.");
  await installFakeClaude(app, {
    requests,
    output: "Keeping the backoff rule.",
    ask: { questions: [{ question: QUESTION, header: "Retry rule", multiSelect: false, options: [
      { label: "Fixed delay", description: "Wait the same time before every attempt" },
      { label: "Backoff", description: "Double the wait after each failure" },
    ] }] },
  });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, "Which retry rule is better?", CLAUDE_CHOICE);
  await openDiscussionRow(window, "Which retry rule is better?");

  await window.waitForSelector(FORM, { timeout: 60_000 });
  const form = await window.evaluate(`document.querySelector(${JSON.stringify(FORM)}).innerText`);
  for (const text of [QUESTION, "Fixed delay", "Backoff", "Double the wait after each failure"]) {
    if (!form.includes(text)) throw new StepFailure(`The question form lacks ${JSON.stringify(text)}: ${JSON.stringify(form)}.`);
  }
  await window.screenshot("01-question-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-question-dark");
  await window.setAppearance("Light");

  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} .agent-question-option`)})].find((option) => option.textContent.includes("Backoff")).click()`);
  await window.waitUntil("Send answers to be enabled", async () => window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} button`)})].find((button) => button.textContent.includes("Send answers"))?.disabled === false`));
  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} button`)})].find((button) => button.textContent.includes("Send answers")).click()`);

  await transcriptShows(window, "Keeping the backoff rule.");
  // The answer went back to the turn as the hook's decision, keyed by the question text.
  const answered = readFileSync(requests, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line))
    .find((line) => line.type === "control_response" && line.response?.request_id === "ask-1");
  const output = answered?.response?.response?.hookSpecificOutput;
  if (output?.permissionDecision !== "allow" || output.updatedInput?.answers?.[QUESTION] !== "Backoff") {
    throw new StepFailure(`The fake Claude Code received ${JSON.stringify(answered)}; expected an allow with the answer Backoff.`);
  }
  await window.waitUntil("the question form to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(FORM)}) === null`), { timeout: 30_000 });
}
