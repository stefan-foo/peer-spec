// Steer now over ACP on the real window: a follow-up queued during a held OpenCode turn has Steer now
// enabled; choosing it sends the message into the running turn (the held fake OpenCode only goes on
// once it receives the second prompt), the message is posted with the follow-up's id and the turn
// finishes with the answer the agent gives after taking it.

import { StepFailure } from "../window.mjs";
import { ask, installFakeOpenCode, invoke, OPENCODE_CHOICE, openCodeChunk, openCodeEnd } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, queueFollowUp, transcriptShows } from "./conversation-steps.mjs";

export const name = "opencode-steer";
export const description =
  "Steer now is enabled on a follow-up queued during a held OpenCode turn; choosing it delivers the message into the turn, which then finishes";

const STEER = `${PANEL_THREAD} button[aria-label^='Steer now with follow-up']`;
const FOLLOW_UP = "Also look at the design document";

export async function run(app) {
  await addFixtureProject(app);
  // The turn is held at its first read of the agent's input: the steered prompt is what releases it.
  await installFakeOpenCode(app, {
    asDefault: true,
    prompt: [
      openCodeChunk("Looking at the requirements. "),
      { read: "frame" },
      openCodeChunk("Then the design document."),
      openCodeEnd,
      { respond: { stopReason: "end_turn" } },
    ],
  });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  const turn = await ask(window, specification.id, "Explain the reading fixture", OPENCODE_CHOICE);
  await openDiscussionRow(window, "Explain the reading fixture");
  await window.waitUntil("the OpenCode turn to run", async () => (await invoke(window, "agent_run", { run_id: turn.submission_id })).status === "Running", { timeout: 30_000 });
  const followUp = await queueFollowUp(window, turn.conversation_id, FOLLOW_UP, "Ask");
  await window.waitUntil("Steer now to be enabled", () =>
    window.evaluate(`(() => { const button = document.querySelector(${JSON.stringify(STEER)}); return button !== null && !button.disabled; })()`),
  { timeout: 30_000 });
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`01-steer-now-enabled-${appearance.toLowerCase()}`);
  }
  await window.setAppearance("Light");

  // Nothing is posted before the agent takes the message.
  const before = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
  if (before.messages.some((message) => message.id === followUp)) throw new StepFailure("The follow-up was posted before it was steered.");
  await window.click(STEER);
  await window.waitUntil("the steered message to be posted", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.id === followUp && message.body === FOLLOW_UP);
  }, { timeout: 60_000 });
  await transcriptShows(window, "Then the design document.");
  await window.waitUntil("the steered row to leave the list", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .pending-request`)}) === null`),
  { timeout: 30_000 });
  await window.screenshot("03-steered-light");
}
