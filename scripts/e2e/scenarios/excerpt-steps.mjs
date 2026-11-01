// Steps for the SPEC-033 scenarios (`message-reply`, `side-chat`): a discussion whose agent answer can be
// selected in the transcript frame, the selection bar over it and the frame's own geometry.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";

/** The question that opens the discussion, which is also its title, and the agent's answer the scenarios select from. */
export const QUESTION = "How is the reading fixture laid out?";
export const ANSWER = "The overview section explains how the reading fixture is laid out and which files it contains.";
/** The words of the answer a scenario selects. */
export const EXCERPT = "reading fixture is laid out";

/** The bar over a selection in a message, and its two actions. */
export const SELECTION_BAR = '[role="toolbar"][aria-label="Reply to the selection"]';

/**
 * Adds the fixture project, installs the scripted Codex (every turn answers `ANSWER`; `options` are
 * `installFakeProvider`'s), asks `QUESTION` through the core and opens the discussion in the pinned panel
 * once its answer is posted. Returns the specification.
 */
export async function openAnsweredDiscussion(app, options = {}) {
  const { window } = app;
  await addFixtureProject(app);
  await installFakeProvider(app, ANSWER, options);
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, ANSWER);
  await window.waitUntil("the turn to complete", async () => (await invoke(window, "agent_run", { run_id: turn.submission_id })).status === "Completed", { timeout: 60_000 });
  return specification;
}

/** The frame's top-left corner in the window, to turn a point of the frame into a window point. */
const frameOrigin = (window, frame) =>
  window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(frame)}).getBoundingClientRect();
    return { x: rect.left, y: rect.top };
  })()`);

/** The centre of the first element matching `selector` in `frame`, in window coordinates; null when there is none. */
export async function centreInFrame(window, frame, selector, text = null) {
  const inFrame = await window.evaluateInFrame(frame, `(() => {
    const element = [...document.querySelectorAll(${JSON.stringify(selector)})]
      .find((candidate) => ${JSON.stringify(text)} === null || candidate.textContent.includes(${JSON.stringify(text)}));
    if (element === undefined) return null;
    element.scrollIntoView({ block: "nearest" });
    const rect = element.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  if (inFrame === null) return null;
  const origin = await frameOrigin(window, frame);
  return { x: origin.x + inFrame.x, y: origin.y + inFrame.y };
}

/** Clicks the first element matching `selector` (holding `text`) in `frame` with the real mouse. */
export async function clickInFrame(window, frame, selector, text = null) {
  const point = await window.waitUntil(`${selector} in the transcript`, () => centreInFrame(window, frame, selector, text));
  await window.clickAt(point.x, point.y);
}

/**
 * Selects `phrase` in the body of the posted message that holds it, in the transcript `frame`: a click in
 * the message first gives the frame the keyboard focus, as pressing a mouse button in it would. Returns the
 * selected text.
 */
export async function selectInMessage(window, phrase, frame = TRANSCRIPT) {
  await clickInFrame(window, frame, "article.discussion-message[id^='message-'] .discussion-message-body", phrase);
  // Let the frame report the click's collapse before the range is set: the renderer sends a selection only when it
  // differs from the one it sent last, so a collapse and a re-selection inside one animation frame report nothing.
  await new Promise((resolve) => setTimeout(resolve, 150));
  const selected = await window.evaluateInFrame(frame, `(() => {
    for (const body of document.querySelectorAll("article.discussion-message[id^='message-'] .discussion-message-body")) {
      const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const at = node.data.indexOf(${JSON.stringify(phrase)});
        if (at < 0) continue;
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + ${JSON.stringify(phrase)}.length);
        const selection = getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        return selection.toString();
      }
    }
    return null;
  })()`);
  if (selected !== phrase) throw new StepFailure(`The transcript has no message text ${JSON.stringify(phrase)} to select.`);
  return selected;
}

/** Clears the selection in the transcript `frame`. */
export const clearSelection = (window, frame = TRANSCRIPT) => window.evaluateInFrame(frame, `getSelection().removeAllRanges()`);

/** Waits until the selection bar offers exactly `labels` (in order) and returns their disabled states. */
export function waitForBar(window, labels) {
  return window.waitUntil(`the selection bar to offer ${labels.join(" and ")}`, () =>
    window.evaluate(`(() => {
      const bar = document.querySelector(${JSON.stringify(SELECTION_BAR)});
      if (bar === null || !bar.checkVisibility()) return null;
      const buttons = [...bar.querySelectorAll("button")];
      return JSON.stringify(buttons.map((button) => button.textContent.trim())) === ${JSON.stringify(JSON.stringify(labels))}
        ? buttons.map((button) => button.getAttribute("aria-disabled") === "true") : null;
    })()`),
  );
}

/** Waits until no selection bar is drawn. */
export const waitForNoBar = (window) =>
  window.waitUntil("the selection bar to go", () => window.evaluate(`document.querySelector(${JSON.stringify(SELECTION_BAR)}) === null`));

/**
 * Presses `key` until the page `expression` holds. The first key pressed after `Input.insertText` (typed
 * text) can be dropped by the browser before it reaches the page, so a key that did nothing is pressed once more;
 * a key that worked is never pressed again.
 */
export async function pressUntil(window, key, description, expression, attempts = 3) {
  for (let attempt = 1; ; attempt += 1) {
    await window.press(key);
    try {
      await window.waitUntil(description, () => window.evaluate(expression), { timeout: 1_500 });
      return;
    } catch (error) {
      if (attempt === attempts) throw error;
    }
  }
}
