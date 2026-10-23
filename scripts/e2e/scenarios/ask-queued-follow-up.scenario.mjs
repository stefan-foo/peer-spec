// A queued follow-up switched to an ask on the real window: during a held Agent turn of the fake
// Codex an Agent follow-up waits in the list; its Ask action takes it out of the queue and your
// agent answers it at once, posted while the turn keeps cooking. Needs fake-codex.exe.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openDiscussionRow, queueFollowUp, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";

export const name = "ask-queued-follow-up";
export const description =
  "the Ask action on a follow-up queued behind a held Agent turn runs it now as an ask, answered while the turn keeps cooking";

const TURN = "Rework the scope section";
const FOLLOW_UP = "Does the design name a retry rule?";
const ANSWER = "Yes, the design names one retry rule.";
const ROWS = ".discussion-thread .pending-request";

const rows = (window) => window.evaluate(`[...document.querySelectorAll(${JSON.stringify(ROWS)})].map((row) => row.innerText)`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const releaseFile = join(app.runDirectory, "release-agent-turn");
  await installFakeProvider(app, "The scope section is reworked.", {
    workSteps: true,
    releaseFile,
    answers: [{ contains: FOLLOW_UP, finalText: ANSWER }],
  });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, TURN, undefined, { answerOnly: false });
  await window.waitUntil(
    "the agent turn to report its command",
    async () => ((await invoke(window, "run_work_steps", { run_id: turn.submission_id })) ?? []).length > 0,
    { timeout: 30_000 },
  );
  const followUp = await queueFollowUp(window, turn.conversation_id, FOLLOW_UP, "Agent");
  await openDiscussionRow(window, TURN);
  await window.waitUntil("the follow-up to wait with an Ask action", () =>
    window.evaluate(`document.querySelector("button[aria-label^='Ask with follow-up “Does the design']") !== null`),
  );
  const listed = await rows(window);
  if (!listed.some((row) => row.includes("Queued · Agent"))) throw new StepFailure(`The follow-up is not queued: ${JSON.stringify(listed)}.`);
  await window.screenshot("01-queued-follow-up");

  await window.click("button[aria-label^='Ask with follow-up “Does the design']");
  await transcriptShows(window, ANSWER);
  await window.waitUntil("the follow-up to leave the list", async () => (await rows(window)).every((row) => !row.includes(FOLLOW_UP)));
  const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
  if (!page.messages.some((message) => message.body === FOLLOW_UP)) throw new StepFailure(`The follow-up ${followUp} was not posted.`);
  const status = (await invoke(window, "agent_run", { run_id: turn.submission_id })).status;
  if (status !== "Running") throw new StepFailure(`The agent turn is ${status} after the ask was answered, not Running.`);
  await window.setAppearance("Light");
  await window.screenshot("02-asked-beside-cooking-turn");
  await window.setAppearance("Dark");
  await window.screenshot("03-asked-beside-cooking-turn-dark");
  await window.setAppearance("Light");

  writeFileSync(releaseFile, "release");
  await transcriptShows(window, "The scope section is reworked.");
}
