// Comment anywhere (SPEC-015 REQ-090, SCN-300): pointer mode from the keyboard in the reader frame,
// the target box over a word, the floating composer in the chosen mode anchored to exactly that word,
// Escape cancelling the composer and then leaving the mode, the selection bar, and a posted comment's pin at
// the end of its word that opens the thread in the Discussions panel (REQ-090.6).

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pointAtWord,
  messageMode,
  POINTED_COMPOSER,
  READER_FRAME,
  setMessageMode,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "comment-anywhere";
export const description =
  "press A, hover a word and click it: the composer opens in Ask mode anchored to that word; Escape cancels, then leaves the mode; a posted comment pins its word and the pin opens the thread";

const POINTER_CONTROL = ".document-bar .pointer-mode-control";

/** The frame's pointer mode, as the host last set it (`undefined` outside pointer mode). */
const framePointerMode = (window) =>
  window.evaluateInFrame(
    READER_FRAME,
    `document.documentElement.dataset.pointerMode ?? null`,
  );

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(
    window,
    "requirements.md",
    "E2E-001 Reading fixture",
  );

  // SCN-300: A in the document, then a word.
  await pointAtWord(window, "a", "small");
  const askKey = await window.evaluate(
    `document.querySelector(${JSON.stringify(`${POINTER_CONTROL} button[aria-label="Ask"]`)})?.getAttribute("aria-pressed")`,
  );
  if (askKey !== "true")
    throw new StepFailure(
      `The A key cap is not pressed while pointing (${String(askKey)}).`,
    );
  await window.screenshot("01-ask-composer");

  const composer = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(POINTED_COMPOSER)});
    return {
      draftId: composer?.dataset.draftId ?? null,
      quote: composer?.querySelector(".comment-composer-quote")?.textContent ?? null,
      focused: composer?.contains(document.activeElement) ?? false,
    };
  })()`);
  const openedMode = await messageMode(window, POINTED_COMPOSER);
  if (openedMode !== "ask")
    throw new StepFailure(
      `The composer opened in ${String(openedMode)}; expected ask.`,
    );
  if (!composer.focused)
    throw new StepFailure("The composer did not take keyboard focus.");
  if (composer.draftId === null)
    throw new StepFailure("The composer names no draft.");
  // The anchor round-trips through rendered-selection resolution: exactly the word, as saved source.
  const anchor = await invoke(window, "read_draft_anchor", {
    draft_id: composer.draftId,
  });
  if (
    anchor?.original?.selected_source !== "small" ||
    anchor.original.kind !== "Passage"
  ) {
    throw new StepFailure(
      `The draft is anchored to ${JSON.stringify(anchor?.original ?? null)}; expected the word "small".`,
    );
  }
  if (!String(composer.quote).includes("small")) {
    throw new StepFailure(
      `The composer quotes ${JSON.stringify(composer.quote)}.`,
    );
  }

  // Alt+1 toggles the agent tag: the composer becomes a plain comment (SPEC-018 REQ-114).
  await window.press("1", { alt: true });
  await window.waitUntil(
    "Alt+1 to remove the agent tag",
    async () => (await messageMode(window, POINTED_COMPOSER)) === "comment",
  );

  // The Ask / Edit segments take their own width with the same centred padding each (prototype
  // `.mode span`), greyed while untagged. An empty plain message has no options ellipsis and its
  // Send is disabled and reads "Start" (a new discussion).
  const controls = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(POINTED_COMPOSER)});
    const group = composer.querySelector('[role="radiogroup"][aria-label="Agent action"]');
    const segments = [...group.querySelectorAll('[role="radio"]')];
    const paddings = segments.map((segment) => {
      const range = document.createRange(); range.selectNodeContents(segment);
      const text = range.getBoundingClientRect(), box = segment.getBoundingClientRect();
      return { start: text.left - box.left, end: box.right - text.right };
    });
    const send = [...composer.querySelectorAll('button[data-variant="prominent"]')].at(-1);
    return { labels: segments.map((segment) => segment.textContent), greyed: segments.every((segment) => segment.disabled),
      paddings, options: composer.querySelector('.composer-options') !== null,
      send: send.textContent.trim(), disabled: send.disabled };
  })()`);
  const sides = controls.paddings.flatMap(({ start, end }) => [start, end]);
  const centred = controls.paddings.every(({ start, end }) => Math.abs(start - end) <= 1);
  const labelsFit = sides.length === 2 * 2 && Math.min(...sides) >= 4;
  const samePadding = Math.max(...sides) - Math.min(...sides) <= 2;
  if (
    controls.labels.join() !== "Ask,Edit" ||
    !controls.greyed ||
    !labelsFit ||
    !centred ||
    !samePadding ||
    controls.options ||
    !controls.disabled ||
    controls.send !== "Start"
  ) {
    throw new StepFailure(`The comment controls are misaligned: ${JSON.stringify(controls)}.`);
  }
  await window.screenshot("01b-comment-composer");

  // Escape cancels the composer and keeps the mode; a second Escape (now in the frame) leaves it.
  await window.press("Escape");
  await window.waitUntil("the composer to close", () =>
    window.evaluate(
      `document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`,
    ),
  );
  if ((await framePointerMode(window)) !== "ask")
    throw new StepFailure("Cancelling the composer left pointer mode.");
  await window.press("Escape");
  await window.waitUntil(
    "pointer mode to end",
    async () => (await framePointerMode(window)) === null,
  );

  // With text selected outside pointer mode, the bar offers Comment, Ask and Edit. The selection runs
  // from the paragraph's first to its last character, as a drag does (text endpoints, not the element).
  await window.evaluateInFrame(
    READER_FRAME,
    `(() => {
    const paragraph = document.querySelector("#document p");
    const walker = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
    const texts = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) texts.push(node);
    const range = document.createRange();
    range.setStart(texts[0], 0);
    range.setEnd(texts.at(-1), texts.at(-1).length);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  })()`,
  );
  await window.waitForSelector(".selection-comment-bar");
  await window.screenshot("02-selection-bar");
  await window.click('.selection-comment-bar button[aria-label="Edit"]');
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
  const editMode = await messageMode(window, POINTED_COMPOSER);
  if (editMode !== "agent")
    throw new StepFailure(
      `Edit opened the composer in ${String(editMode)}; expected agent.`,
    );
  await window.press("Escape");
  await window.waitUntil("the selection's composer to close", () =>
    window.evaluate(
      `document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`,
    ),
  );

  // REQ-090.6: a posted comment stays in the text as a pin at the end of its word, the word tinted; the
  // pin opens the thread in the Discussions panel.
  await pointAtWord(window, "c", "small");
  await setMessageMode(window, POINTED_COMPOSER, "comment");
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type("E2E pinned comment");
  await window.press("Enter");
  await window.waitUntil("the pointed composer to close", () =>
    window.evaluate(
      `document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`,
    ),
  );
  await window.waitUntil("a pin at the end of the word", () =>
    window.evaluateInFrame(
      READER_FRAME,
      `(() => {
      const pin = document.querySelector("button.discussion-pin");
      return pin !== null && !pin.hidden;
    })()`,
    ),
  );
  const pin = await window.evaluateInFrame(
    READER_FRAME,
    `(() => {
    const pin = document.querySelector("button.discussion-pin");
    const paragraph = document.querySelector("#document p");
    const walker = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
    let word = null;
    // The first visible character after the word: the pin must not cover it.
    let next = null;
    for (let node = walker.nextNode(); node && next === null; node = walker.nextNode()) {
      let from = 0;
      if (word === null) {
        const match = [...node.data.matchAll(/[A-Za-z]+/g)].find((candidate) => candidate[0] === "small");
        if (match === undefined) continue;
        const range = document.createRange();
        range.setStart(node, match.index);
        range.setEnd(node, match.index + 5);
        word = range.getBoundingClientRect();
        from = match.index + 5;
      }
      const at = node.data.slice(from).search(/\\S/);
      if (at === -1) continue;
      const range = document.createRange();
      range.setStart(node, from + at);
      range.setEnd(node, from + at + 1);
      next = range.getBoundingClientRect();
    }
    const rect = pin.getBoundingClientRect();
    return {
      label: pin.getAttribute("aria-label"),
      // Initials, or the discussion glyph when the starter is not known.
      face: pin.querySelector("svg") !== null ? "glyph" : pin.textContent.trim(),
      left: rect.left, top: rect.top, width: rect.width, height: rect.height,
      wordRight: word?.right ?? null, wordMiddle: word === null ? null : word.top + word.height / 2,
      nextLeft: next?.left ?? null, nextMiddle: next === null ? null : next.top + next.height / 2,
      tinted: CSS.highlights?.get("peer-spec-discussion-anchor-open")?.size
        + CSS.highlights?.get("peer-spec-discussion-anchor")?.size,
    };
  })()`,
  );
  if (!String(pin.label).startsWith("Discussion: "))
    throw new StepFailure(`The pin is labelled ${JSON.stringify(pin.label)}.`);
  if (pin.face === "")
    throw new StepFailure(
      "The pin shows neither initials nor the discussion glyph.",
    );
  if (
    pin.wordRight === null ||
    Math.abs(pin.left - pin.wordRight) > 6 ||
    Math.abs(pin.top + pin.height / 2 - pin.wordMiddle) > 4
  ) {
    throw new StepFailure(
      `The pin is at ${JSON.stringify(pin)}; expected just after the word "small".`,
    );
  }
  // The pin sits in room reserved after the word, over neither the word nor the text after it on its line.
  if (
    pin.left < pin.wordRight ||
    (pin.nextLeft !== null &&
      Math.abs(pin.nextMiddle - pin.wordMiddle) < pin.height / 2 &&
      pin.left + pin.width > pin.nextLeft)
  ) {
    throw new StepFailure(
      `The pin at ${JSON.stringify(pin)} covers the text around the word "small".`,
    );
  }
  if (!(pin.tinted >= 1))
    throw new StepFailure("The pinned word is not tinted.");
  await window.screenshot("03-pinned-word");

  await showPanelList(window);
  const frame = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { x: rect.left, y: rect.top };
  })()`);
  await window.clickAt(
    frame.x + pin.left + pin.width / 2,
    frame.y + pin.top + pin.height / 2,
  );
  await window.waitForSelector(PANEL_THREAD);
  await window.waitUntil("the thread to show the pinned comment", () =>
    window.evaluateInFrame(
      `${PANEL_THREAD} iframe.content-surface-frame`,
      `document.body.innerText.includes("E2E pinned comment")`,
    ),
  );
  const open = await window.evaluateInFrame(
    READER_FRAME,
    `document.querySelector("button.discussion-pin")?.classList.contains("discussion-pin-open") ?? false`,
  );
  if (!open)
    throw new StepFailure("The pin of the open thread is not marked open.");
  await window.screenshot("04-pin-opens-thread");
}
