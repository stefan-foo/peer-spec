// Sending a message in a discussion brings the transcript to its end, even when the reader had
// scrolled up, and an answer names its model as the picker does ("Fixture · High", not the stored id
// "fixture"). Needs fake-codex.exe.
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, openDiscussionRow, sendMessage, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, setRecipient } from "./fixture-project.mjs";

export const name = "discussion-send-scroll";
export const description =
  "Sending a message scrolls a transcript the reader had scrolled up to its end; an answer shows the model's picker name";

const QUESTION = "Summarize the reading fixture";
const SCROLLER = `${PANEL_THREAD} .content-surface-scroller`;
const ANSWER = Array.from({ length: 40 }, (_, line) => `Paragraph ${String(line + 1)} of a long answer.`).join("\n\n");

const position = (window) =>
  window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(SCROLLER)});
    return { top: scroller.scrollTop, room: scroller.scrollHeight - scroller.clientHeight };
  })()`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await installFakeProvider(app, ANSWER);
  // The window adopts the discovery the core announces, so the composer and the transcript know the model's name.
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await ask(window, specification.id, QUESTION, undefined, { answerOnly: false });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "Paragraph 40 of a long answer.");
  await window.waitForSelector(FIELD);
  await setRecipient(window, PANEL_THREAD, "own_agent");

  await window.waitUntil("the answer to name its model as the picker does", () =>
    window.evaluateInFrame(
      TRANSCRIPT,
      `[...document.querySelectorAll(".discussion-message-meta")].some((meta) => meta.textContent === "Fixture · High")`,
    ),
  );

  // Reading from the top, far from the end. A transcript that is still laying out (the answer's
  // paragraphs, the model name) keeps its end in view and moves a scroll back, so scroll until it stays.
  const reading = await window.waitUntil("the transcript to stay scrolled up", async () => {
    await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTo({ top: 0, behavior: "instant" })`);
    await new Promise((resolve) => setTimeout(resolve, 300));
    const shown = await position(window);
    return shown.top <= 5 ? shown : null;
  });
  if (reading.room < 200) throw new StepFailure(`The transcript has only ${String(reading.room)} px to scroll; the check needs more.`);
  await window.screenshot("01-scrolled-up");

  await sendMessage(window, "Then shorten it");
  await window.waitUntil("the transcript to be scrolled to its end after sending", async () => {
    const shown = await position(window);
    return shown.top > 0 && shown.room - shown.top <= 4;
  });
  await window.screenshot("02-after-send");
}
