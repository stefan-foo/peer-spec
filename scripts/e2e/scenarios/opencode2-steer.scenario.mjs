// Steer now over OpenCode 2.x's HTTP server on the real window: a follow-up queued during a held
// turn of the fake OpenCode 2.x server is steered into it. The fake records the message and takes it
// into the running turn, which goes on for a few seconds; the message is posted with the follow-up's
// id while the turn still runs (confirmed when OpenCode records it, not when the turn ends), and the
// turn then finishes with the answer it gives after taking it. Needs fake-opencode.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeOpenCode2, invoke, OPENCODE2_CHOICE } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, queueFollowUp, runStatus, TRANSCRIPT } from "./conversation-steps.mjs";

export const name = "opencode2-steer";
export const description =
  "Steer now on a follow-up queued during a held fake OpenCode 2.x turn posts the message while the turn still runs (early acknowledgement on delivery) and the turn then finishes with the answer it gives after taking it";

const STEER = `${PANEL_THREAD} button[aria-label^='Steer with follow-up']`;
const EARLIER = "Looking at the requirements.";
const FOLLOW_UP = "Also look at the design document";
const ANSWER = "Then the design document.";

export async function run(app) {
  await addFixtureProject(app);
  // The turn waits for a steer; after taking it, it works for 5 seconds before answering.
  const requests = await installFakeOpenCode2(app, {
    turns: [[{ text: EARLIER }, { wait_steer: true }]],
    steer_steps: [{ sleep: 5000 }, { text: ANSWER }],
  });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  const turn = await ask(window, specification.id, "Explain the reading fixture", OPENCODE2_CHOICE);
  await openDiscussionRow(window, "Explain the reading fixture");
  await window.waitUntil("the OpenCode turn to run", async () => (await runStatus(window, turn.submission_id)) === "Running", { timeout: 30_000 });
  const followUp = await queueFollowUp(window, turn.conversation_id, FOLLOW_UP, "Ask");
  await window.waitUntil("Steer now to be enabled", () =>
    window.evaluate(`(() => { const button = document.querySelector(${JSON.stringify(STEER)}); return button !== null && !button.disabled; })()`),
  { timeout: 30_000 });
  await window.screenshot("01-steer-now-enabled");

  await window.click(STEER);
  await window.waitUntil("the steered message to be posted", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.id === followUp && message.body === FOLLOW_UP);
  }, { timeout: 30_000 });
  const running = await runStatus(window, turn.submission_id);
  if (running !== "Running") throw new StepFailure(`The steer was confirmed only after the turn ended (the run is ${running}).`);
  await window.screenshot("02-steered-while-running");
  const steer = requests().find((request) => request.path.endsWith("/prompt") && request.body.delivery === "steer");
  if (steer?.body?.text !== FOLLOW_UP) throw new StepFailure(`The fake OpenCode received the steer ${JSON.stringify(steer)}.`);

  await window.waitUntil("earlier commentary, steer and posted answer in order", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const rows = [...document.querySelectorAll('.discussion-transcript > article')];
    const index = (text) => rows.findIndex(row => row.textContent.includes(text));
    const earlier = index(${JSON.stringify(EARLIER)});
    const steer = index(${JSON.stringify(FOLLOW_UP)});
    const answer = index(${JSON.stringify(ANSWER)});
    return earlier >= 0 && earlier < steer && steer < answer && rows[answer].id.startsWith('message-');
  })()`), { timeout: 30_000 });
  await window.waitUntil("the steered row to leave the list", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .pending-request`)}) === null`),
  { timeout: 30_000 });
  await window.screenshot("03-finished");
}
