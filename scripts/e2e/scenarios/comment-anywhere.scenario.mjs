// Comment anywhere (SPEC-015 REQ-090, SCN-300; SPEC-020 D3): pointer mode from the keyboard in the reader
// frame (C for Chat, A for Your agent; E is gone), the target box over a word, the floating composer with
// To chosen by the key, anchored to exactly that word, Escape cancelling the composer and then leaving
// the mode, the selection bar, and a posted comment's pin at the end of its word that opens the thread in
// the Discussions panel (REQ-090.6). SPEC-034 D8: in A mode on the Mermaid diagram of design.md a click anchors the
// composer to the whole diagram with the point pointed at, and a drag with the box, in fractions of the diagram.

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pointAtWord,
  recipient,
  POINTED_COMPOSER,
  READER_FRAME,
  setRecipient,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "comment-anywhere";
export const description =
  "press A, hover a word and click it: the composer opens To Your agent anchored to that word; Alt+1 switches it to a note; Escape cancels, then leaves the mode; the selection bar offers Chat and Your agent only; a posted comment pins its word and the pin opens the thread; on a Mermaid diagram a click names a point and a drag a box";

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
    `document.querySelector(${JSON.stringify(`${POINTER_CONTROL} button[aria-label="Your agent"]`)})?.getAttribute("aria-pressed")`,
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
  const openedTo = await recipient(window, POINTED_COMPOSER);
  if (openedTo !== "own_agent")
    throw new StepFailure(
      `The composer opened To ${String(openedTo)}; expected own_agent.`,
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

  // Alt+1 switches Your agent to Chat (a note in a discussion only you read; SPEC-020 D2).
  await window.press("1", { alt: true });
  await window.waitUntil(
    "Alt+1 to switch To to a note",
    async () => (await recipient(window, POINTED_COMPOSER)) === "chat",
  );

  // No Ask / Edit control exists any more. An empty note has no options ellipsis and its Send is disabled.
  const controls = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(POINTED_COMPOSER)});
    const send = composer.querySelector('button[data-variant="prominent"][aria-label="Send"]');
    return { actionControl: composer.querySelector('[role="radiogroup"][aria-label="Agent action"], .composer-tag') !== null,
      chip: composer.querySelector(".composer-to-chip")?.getAttribute("aria-label") ?? null,
      options: composer.querySelector('.composer-options') !== null,
      disabled: send.disabled };
  })()`);
  if (controls.actionControl || controls.chip !== "To: Note" || controls.options || !controls.disabled) {
    throw new StepFailure(`The note composer is wrong: ${JSON.stringify(controls)}.`);
  }
  await window.screenshot("01b-comment-composer");

  // Escape cancels the composer and keeps the mode; a second Escape (now in the frame) leaves it.
  await window.press("Escape");
  await window.waitUntil("the composer to close", () =>
    window.evaluate(
      `document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`,
    ),
  );
  if ((await framePointerMode(window)) !== "own_agent")
    throw new StepFailure("Cancelling the composer left pointer mode.");
  await window.press("Escape");
  await window.waitUntil(
    "pointer mode to end",
    async () => (await framePointerMode(window)) === null,
  );

  // With text selected outside pointer mode, the bar offers Chat (C) and Your agent (A), no Edit. The selection runs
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
  const choices = await window.evaluate(
    `[...document.querySelectorAll(".selection-comment-bar button")].map((button) => button.getAttribute("aria-label"))`,
  );
  if (!choices.includes("Chat") || !choices.includes("Your agent") || choices.includes("Edit")) {
    throw new StepFailure(`The selection bar offers ${JSON.stringify(choices)}; expected Chat and Your agent, no Edit.`);
  }
  await window.click('.selection-comment-bar button[aria-label="Your agent"]');
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
  const selectionTo = await recipient(window, POINTED_COMPOSER);
  if (selectionTo !== "own_agent")
    throw new StepFailure(
      `Your agent opened the composer To ${String(selectionTo)}; expected own_agent.`,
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
  await setRecipient(window, POINTED_COMPOSER, "chat");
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

  await pointOnDiagram(window);
}

/** The diagram place of the pointed composer's draft anchor. */
async function pointedDiagramPlace(window) {
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
  const draftId = await window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)})?.dataset.draftId ?? null`);
  const anchor = await invoke(window, "read_draft_anchor", { draft_id: draftId });
  if (anchor?.original?.kind !== "WholeDiagram") {
    throw new StepFailure(`The diagram's draft is anchored to ${JSON.stringify(anchor?.original ?? null)}; expected the whole diagram.`);
  }
  return anchor.original.diagram_place ?? null;
}

/** Closes the pointed composer and waits until it is gone. */
async function closePointedComposer(window) {
  await window.press("Escape");
  await window.waitUntil("the composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
}

/**
 * SPEC-034 D8: in Your agent mode a click on a rendered Mermaid diagram names the point and a drag the box,
 * in fractions of the diagram, with its drawn size; the anchor stays the whole diagram.
 */
async function pointOnDiagram(window) {
  await openFixtureDocument(window, "design.md", "E2E-001 Design");
  await window.waitUntil("the Mermaid diagram to render", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector(".diagram-source svg") !== null`), { timeout: 20_000 });
  const frame = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { x: rect.left, y: rect.top };
  })()`);
  await window.clickAt(frame.x + 80, frame.y + 40);
  await window.press("a");
  await window.waitUntil("the reader to enter own_agent pointer mode", async () => (await framePointerMode(window)) === "own_agent");
  const drawing = await window.evaluateInFrame(READER_FRAME, `(() => {
    const svg = document.querySelector(".diagram-source svg");
    svg.scrollIntoView({ block: "center" });
    const rect = svg.getBoundingClientRect();
    return { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  })()`);
  const at = (fx, fy) => ({ x: frame.x + drawing.left + drawing.width * fx, y: frame.y + drawing.top + drawing.height * fy });
  const near = (value, expected) => Math.abs(value - expected) < 0.03;

  const point = at(0.3, 0.4);
  await window.clickAt(point.x, point.y);
  const pointed = await pointedDiagramPlace(window);
  if (pointed === null || !("Point" in pointed) || !near(pointed.Point.x, 0.3) || !near(pointed.Point.y, 0.4) || !(pointed.Point.diagram_width >= 1)) {
    throw new StepFailure(`A click on the diagram names ${JSON.stringify(pointed)}; expected the point (0.3, 0.4).`);
  }
  await window.screenshot("05-diagram-point");
  await closePointedComposer(window);

  const from = at(0.2, 0.2);
  const to = at(0.6, 0.7);
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...from });
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  for (const step of [0.25, 0.5, 0.75, 1]) {
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x + (to.x - from.x) * step, y: from.y + (to.y - from.y) * step, button: "left", buttons: 1 });
  }
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
  const boxed = await pointedDiagramPlace(window);
  if (boxed === null || !("Box" in boxed) || !near(boxed.Box.x, 0.2) || !near(boxed.Box.y, 0.2) || !near(boxed.Box.width, 0.4) || !near(boxed.Box.height, 0.5)) {
    throw new StepFailure(`A drag over the diagram names ${JSON.stringify(boxed)}; expected the box (0.2, 0.2, 0.4, 0.5).`);
  }
  await window.screenshot("06-diagram-box");
  await closePointedComposer(window);
  await window.press("Escape");
}
