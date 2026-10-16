// SPEC-020 SCN-396 (single-app part): with To on Your agent and an empty field, Send becomes Play
// ("Continue conversation"); pressing it makes the agent respond to what was written since, without
// posting a new message. Here the earlier message is a note of the same person; the case of another
// person's message needs a second app and is not covered.

import { StepFailure } from "../window.mjs";
import {
  expectRecipient,
  FIELD,
  sendMessage,
  startDiscussion,
  messageCounts,
  transcriptShows,
} from "./conversation-steps.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "composer-play";
export const description =
  "after a note, switching To to Your agent with an empty field shows Play instead of Send; pressing it makes the agent answer without posting another message";

const NOTE = "The retry limit should be three";
const ANSWER = "Noted: the retry limit is three.";
const COMPOSER = `${PANEL_THREAD} .composer`;
const PLAY = `${COMPOSER} button[aria-label="Continue conversation"]`;
const SEND = `${COMPOSER} button[aria-label="Send"]`;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, JSON.stringify({ answer: ANSWER, proposal: null }));

  // A note runs no agent; with Your agent chosen and nothing typed, Play replaces Send.
  await startDiscussion(window);
  await setRecipient(window, PANEL_THREAD, "chat");
  await sendMessage(window, NOTE);
  await transcriptShows(window, NOTE);
  await window.click(FIELD);
  await window.press("1", { alt: true });
  await expectRecipient(window, "own_agent");
  await window.waitForSelector(PLAY);
  // Play is enabled once the core has answered whether the agent can continue (a moment after the switch).
  const read = () => window.evaluate(`({
    play: document.querySelector(${JSON.stringify(PLAY)})?.disabled ?? null,
    send: document.querySelector(${JSON.stringify(SEND)}) !== null,
  })`);
  const state = await window.waitUntil("Play to be enabled", async () => {
    const current = await read();
    return current.play === false ? current : null;
  }).catch(async (error) => {
    throw new StepFailure(`With Your agent and an empty field the composer shows ${JSON.stringify(await read())}; expected an enabled Play and no Send (${error.message}).`);
  });
  if (state.send) {
    throw new StepFailure(`With Your agent and an empty field the composer shows ${JSON.stringify(state)} (Send present); expected an enabled Play and no Send.`);
  }
  await window.screenshot("01-play");

  // Typing brings Send back; clearing the text brings Play back.
  await window.type("x");
  await window.waitForSelector(SEND);
  await window.press("Backspace");
  await window.waitForSelector(PLAY);

  // Play: the agent answers the note; no message of the person's is added.
  await window.click(PLAY);
  await transcriptShows(window, ANSWER);
  const counts = await messageCounts(window, specification.id);
  if (counts.human !== 1 || counts.agent !== 1) {
    throw new StepFailure(`The discussion holds ${JSON.stringify(counts)}; expected the one note and one answer (Play posts no message).`);
  }
  await window.screenshot("02-answered");
}
