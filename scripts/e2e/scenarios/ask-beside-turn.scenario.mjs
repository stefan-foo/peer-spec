// An ask beside a cooking turn on the real window: an Agent turn of the fake Codex is held, the
// person writes `/ask …` in the reply composer (the mode indicator switches to Ask and the word
// leaves the text) and sends it with Enter; the ask is answered and posted while the turn is still
// cooking, and the turn ends with its own answer once released. Needs fake-codex.exe.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, sendButton, setRecipient } from "./fixture-project.mjs";

export const name = "ask-beside-turn";
export const description =
  "an ask typed with /ask during a held Agent turn is answered and posted while the turn keeps cooking";

const TURN = "Tighten the reading fixture";
const QUESTION = "Which file holds the overview?";
const ANSWER = "The overview is in requirements.md.";
const MODE = `${PANEL_THREAD} .composer-mode`;

const runStatus = async (window, runId) => (await invoke(window, "agent_run", { run_id: runId })).status;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const releaseFile = join(app.runDirectory, "release-agent-turn");
  await installFakeProvider(app, "The agent turn is done.", {
    workSteps: true,
    releaseFile,
    answers: [{ contains: QUESTION, finalText: ANSWER }],
  });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, TURN, undefined, { answerOnly: false });
  await window.waitUntil(
    "the agent turn to report its command",
    async () => ((await invoke(window, "run_work_steps", { run_id: turn.submission_id })) ?? []).length > 0,
    { timeout: 30_000 },
  );
  await openDiscussionRow(window, TURN);
  await window.waitForSelector(FIELD);
  await setRecipient(window, PANEL_THREAD, "own_agent");

  // `/ask` as a whole word switches the composer to Ask and leaves the text.
  await window.click(FIELD);
  await window.type(`/ask ${QUESTION}`);
  await window.waitUntil("the mode indicator to show Ask", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(MODE)})?.dataset.mode === "ask"`),
  );
  const field = await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value`);
  if (field.includes("/ask")) throw new StepFailure(`The /ask word stayed in the text: ${JSON.stringify(field)}.`);
  await window.waitUntil("Send to be enabled", async () => (await sendButton(window, PANEL_THREAD))?.disabled === false);
  await window.screenshot("01-ask-typed-during-turn");
  await window.press("Enter");

  // The ask is answered while the agent turn keeps cooking.
  await transcriptShows(window, ANSWER);
  const status = await runStatus(window, turn.submission_id);
  if (status !== "Running") throw new StepFailure(`The agent turn is ${status} after the ask was answered, not Running.`);
  await window.setAppearance("Light");
  await window.screenshot("02-answer-beside-cooking-turn");
  await window.setAppearance("Dark");
  await window.screenshot("03-answer-beside-cooking-turn-dark");
  await window.setAppearance("Light");

  // Released, the turn ends with its own answer.
  writeFileSync(releaseFile, "release");
  await transcriptShows(window, "The agent turn is done.");
  await window.waitUntil("the agent turn to complete", async () => (await runStatus(window, turn.submission_id)) === "Completed", {
    timeout: 60_000,
  });
  await window.screenshot("04-turn-completed");
}
