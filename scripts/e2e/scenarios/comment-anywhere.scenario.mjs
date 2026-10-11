// Comment anywhere (SPEC-015 REQ-090, SCN-300): pointer mode from the keyboard in the reader frame,
// the target box over a word, the floating composer in the chosen mode anchored to exactly that word,
// Escape cancelling the composer and then leaving the mode, and the selection bar.

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
} from "./fixture-project.mjs";

export const name = "comment-anywhere";
export const description =
  "press A, hover a word and click it: the composer opens in Ask mode anchored to that word; Escape cancels, then leaves the mode";

const POINTER_CONTROL = ".titlebar-content .pointer-mode-control";

/** The frame's pointer mode, as the host last set it (`undefined` outside pointer mode). */
const framePointerMode = (window) =>
  window.evaluateInFrame(READER_FRAME, `document.documentElement.dataset.pointerMode ?? null`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // SCN-300: A in the document, then a word.
  await pointAtWord(window, "a", "small");
  const askKey = await window.evaluate(
    `document.querySelector(${JSON.stringify(`${POINTER_CONTROL} button[aria-label="Ask"]`)})?.getAttribute("aria-pressed")`,
  );
  if (askKey !== "true") throw new StepFailure(`The A key cap is not pressed while pointing (${String(askKey)}).`);
  await window.screenshot("01-ask-composer");

  const composer = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(POINTED_COMPOSER)});
    return {
      draftId: composer?.dataset.draftId ?? null,
      mode: composer?.querySelector('select[aria-label="Message mode"]')?.value ?? null,
      quote: composer?.querySelector(".comment-composer-quote")?.textContent ?? null,
      focused: composer?.contains(document.activeElement) ?? false,
    };
  })()`);
  if (composer.mode !== "ask") throw new StepFailure(`The composer opened in ${String(composer.mode)}; expected ask.`);
  if (!composer.focused) throw new StepFailure("The composer did not take keyboard focus.");
  if (composer.draftId === null) throw new StepFailure("The composer names no draft.");
  // The anchor round-trips through rendered-selection resolution: exactly the word, as saved source.
  const anchor = await invoke(window, "read_draft_anchor", { draft_id: composer.draftId });
  if (anchor?.original?.selected_source !== "small" || anchor.original.kind !== "Passage") {
    throw new StepFailure(`The draft is anchored to ${JSON.stringify(anchor?.original ?? null)}; expected the word "small".`);
  }
  if (!String(composer.quote).includes("small")) {
    throw new StepFailure(`The composer quotes ${JSON.stringify(composer.quote)}.`);
  }

  // Alt+2 and Alt+1 switch the composer's mode.
  await window.press("1", { alt: true });
  await window.waitUntil("Alt+1 to choose Comment", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${POINTED_COMPOSER} select[aria-label="Message mode"]`)})?.value === "comment"`),
  );

  // Escape cancels the composer and keeps the mode; a second Escape (now in the frame) leaves it.
  await window.press("Escape");
  await window.waitUntil("the composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
  if ((await framePointerMode(window)) !== "ask") throw new StepFailure("Cancelling the composer left pointer mode.");
  await window.press("Escape");
  await window.waitUntil("pointer mode to end", async () => (await framePointerMode(window)) === null);

  // With text selected outside pointer mode, the bar offers Comment, Ask and Edit.
  await window.evaluateInFrame(READER_FRAME, `(() => {
    const paragraph = document.querySelector("#document p");
    const range = document.createRange();
    range.selectNodeContents(paragraph);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  })()`);
  await window.waitForSelector(".selection-comment-bar");
  await window.screenshot("02-selection-bar");
  await window.click('.selection-comment-bar button[aria-label="Edit"]');
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
  const editMode = await window.evaluate(
    `document.querySelector(${JSON.stringify(`${POINTED_COMPOSER} select[aria-label="Message mode"]`)})?.value ?? null`,
  );
  if (editMode !== "agent") throw new StepFailure(`Edit opened the composer in ${String(editMode)}; expected agent.`);
  await window.press("Escape");
  await window.waitUntil("the selection's composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
}
