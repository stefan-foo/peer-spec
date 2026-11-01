// The hover Copy actions of the shared renderer: a transcript message's hover row (its relative
// time and Copy) and every rendered code block's Copy in its upper right, in a discussion's
// transcript and in a document. The renderer never writes the clipboard: it posts copyMessage or
// copyCode to the host, which writes it and answers peerSpecCopyFinished, and only then does the
// button show its check. The clipboard is read from outside the app (Windows PowerShell Get-Clipboard),
// after a sentinel replaced it, so a stale clipboard cannot pass.

import { spawnSync } from "node:child_process";

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  READER_FRAME,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "copy-actions";
export const description =
  "hover a transcript message (time and Copy row, light and dark, flush under its message so the pointer can reach it, no overlap, 16 px gaps), copy the message and a code block from it (clipboard read back), see the check and its reset, and Copy on a document's code block";
/** Runs alone: it reads the system clipboard. */
export const exclusive = true;

const TRANSCRIPT_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const MESSAGE = "article.discussion-message[id^='message-']";
const SENTINEL = "e2e-clipboard-sentinel";

const CODE = "const answer = 42;\nconsole.log(answer);";
const FIRST_MESSAGE = `Here is the plan:\n\n\`\`\`js\n${CODE}\n\`\`\`\n\nThen we ship it.`;
const SECOND_MESSAGE = "Second message with **bold** text and `inline code`.";

/** Runs a Windows PowerShell command and returns its standard output. */
function powershell(command) {
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", command], { encoding: "utf8" });
  if (result.status !== 0) throw new StepFailure(`PowerShell failed (${command}): ${result.stderr.trim()}`);
  return result.stdout;
}

/** Replaces the system clipboard with a sentinel so a later read proves the app wrote it. */
function setSentinel() {
  powershell(`Set-Clipboard -Value '${SENTINEL}'`);
}

/** The system clipboard's text with Windows line breaks read back as the Markdown's. */
function readClipboard() {
  const text = powershell("[Console]::OutputEncoding = [Text.Encoding]::UTF8; [Console]::Out.Write((Get-Clipboard -Raw))");
  return text.replaceAll("\r\n", "\n");
}

/** Waits until the app has replaced the sentinel and returns what it wrote. */
async function clipboardAfterCopy(window, description) {
  let text = SENTINEL;
  await window.waitUntil(`the clipboard to hold ${description}`, async () => {
    text = readClipboard();
    return text !== SENTINEL;
  });
  return text;
}

/** Sets the composer inside `scope` to Chat, types `text` (line breaks included) and sends it. */
async function postComment(window, scope, text) {
  await setRecipient(window, scope, "chat");
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Waits until the frame of `frameSelector` holds `count` elements matching `selector`. */
const frameHasCount = (window, frameSelector, selector, count) =>
  window.waitUntil(`${String(count)} x ${selector} in ${frameSelector}`, () =>
    window.evaluateInFrame(frameSelector, `document.querySelectorAll(${JSON.stringify(selector)}).length >= ${String(count)}`),
  );

/**
 * The window-coordinate rectangle of the `index`th element matching `selector` in the frame, after
 * the content surface's scroller was moved to show it.
 */
async function frameRect(window, frameSelector, selector, index) {
  const inFrame = () =>
    window.evaluateInFrame(frameSelector, `(() => {
      const element = document.querySelectorAll(${JSON.stringify(selector)})[${String(index)}];
      if (element === undefined) return null;
      const rect = element.getBoundingClientRect();
      return { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
    })()`);
  const first = await inFrame();
  if (first === null) throw new StepFailure(`No ${selector} #${String(index)} in ${frameSelector}.`);
  await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(frameSelector)});
    const scroller = frame.closest(".content-surface-scroller");
    if (scroller === null) return;
    const bounds = scroller.getBoundingClientRect();
    const top = frame.getBoundingClientRect().top + ${String(first.top)};
    if (top < bounds.top + 16 || top + ${String(first.height)} > bounds.bottom - 40) {
      scroller.scrollTop += top - bounds.top - (bounds.height - ${String(first.height)}) / 2;
    }
  })()`);
  await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))");
  const rect = await inFrame();
  const origin = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(frameSelector)}).getBoundingClientRect();
    return { left: rect.left, top: rect.top };
  })()`);
  return { x: origin.left + rect.left, y: origin.top + rect.top, width: rect.width, height: rect.height };
}

const centre = (rect) => ({ x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 });

/** Moves the real mouse onto the middle of the `index`th `selector` of the frame. */
async function hoverElement(window, frameSelector, selector, index) {
  const { x, y } = centre(await frameRect(window, frameSelector, selector, index));
  await window.hoverAt(x, y);
}

/** Clicks the middle of the `index`th `selector` of the frame with the real mouse. */
async function clickElement(window, frameSelector, selector, index) {
  const { x, y } = centre(await frameRect(window, frameSelector, selector, index));
  await window.clickAt(x, y);
}

/** The computed opacity of the `index`th `selector` of the frame. */
const opacityOf = (window, frameSelector, selector, index) =>
  window.evaluateInFrame(frameSelector, `Number(getComputedStyle(document.querySelectorAll(${JSON.stringify(selector)})[${String(index)}]).opacity)`);

/** Waits until the hovered element's Copy control is fully drawn. */
const waitForShown = (window, frameSelector, selector, index, what) =>
  window.waitUntil(`${what} to be shown on hover`, async () => (await opacityOf(window, frameSelector, selector, index)) === 1);

/** Chooses the Light or Dark appearance in Settings > General. */
async function setAppearance(window, appearance) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** Hover state of message `index`: the rows' boxes and visibility, read in the transcript frame. */
const hoverGeometry = (window, index) =>
  window.evaluateInFrame(TRANSCRIPT_FRAME, `(() => {
    const messages = [...document.querySelectorAll(${JSON.stringify(MESSAGE)})];
    const message = messages[${String(index)}];
    const next = messages[${String(index + 1)}];
    const box = (element) => {
      const rect = element.getBoundingClientRect();
      return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
    };
    const actions = message.querySelector(":scope > .discussion-message-actions");
    const time = actions.querySelector(".discussion-message-time");
    const button = actions.querySelector(".message-copy-control");
    return {
      message: box(message),
      next: next === undefined ? null : box(next),
      actions: box(actions),
      button: box(button),
      time: time === null ? null : { text: time.textContent.trim(), title: time.title, datetime: time.getAttribute("datetime") },
      buttonLabel: button.getAttribute("aria-label"),
      viewportWidth: document.documentElement.clientWidth,
      gaps: messages.slice(1).map((entry, at) => entry.getBoundingClientRect().top - messages[at].getBoundingClientRect().bottom),
    };
  })()`);

export async function run(app) {
  const { window } = app;
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 800, deviceScaleFactor: 1, mobile: false });
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  // A new data directory follows the system appearance; the first captures are in Light explicitly.
  await setAppearance(window, "Light");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // 1. Two comments in one discussion: the first holds a fenced code block.
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
  await postComment(window, PANEL_THREAD, FIRST_MESSAGE);
  await frameHasCount(window, TRANSCRIPT_FRAME, MESSAGE, 1);
  await postComment(window, PANEL_THREAD, SECOND_MESSAGE);
  await frameHasCount(window, TRANSCRIPT_FRAME, MESSAGE, 2);
  await frameHasCount(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable] > code", 1);

  // The renderer adds a Copy to each message's hover row and to the code block, hidden until hovered.
  const controls = await window.evaluateInFrame(TRANSCRIPT_FRAME, `({
    messageControls: document.querySelectorAll(${JSON.stringify(`${MESSAGE} > .discussion-message-actions > button.message-copy-control`)}).length,
    codeControls: document.querySelectorAll("pre[data-peer-spec-copyable] > button.code-copy-control").length,
    codeBlocks: document.querySelectorAll("pre > code").length,
  })`);
  if (controls.messageControls !== 2) throw new StepFailure(`Expected a Copy in each of the 2 hover rows, found ${String(controls.messageControls)}.`);
  if (controls.codeBlocks !== controls.codeControls) {
    throw new StepFailure(`${String(controls.codeBlocks)} code blocks but ${String(controls.codeControls)} code Copy buttons.`);
  }

  // 2. Hover the first message: the row (time and Copy) shows in the gap, clear of the next message.
  const ROW = ".discussion-message-actions";
  const MESSAGE_COPY = `${MESSAGE} > ${ROW} > .message-copy-control`;
  const hiddenBefore = await opacityOf(window, TRANSCRIPT_FRAME, `${MESSAGE} > ${ROW}`, 0);
  if (hiddenBefore !== 0) throw new StepFailure(`The hover row is drawn (opacity ${String(hiddenBefore)}) before any hover.`);
  await hoverElement(window, TRANSCRIPT_FRAME, MESSAGE, 0);
  await waitForShown(window, TRANSCRIPT_FRAME, `${MESSAGE} > ${ROW}`, 0, "the first message's row");
  const geometry = await hoverGeometry(window, 0);
  if (geometry.time === null || geometry.time.text === "") throw new StepFailure("The hover row has no relative time.");
  if (geometry.time.title === "" || geometry.time.datetime === null) throw new StepFailure(`The time lacks its full date or datetime: ${JSON.stringify(geometry.time)}.`);
  if (geometry.next === null) throw new StepFailure("The second message is missing.");
  if (Math.abs(geometry.actions.top - geometry.message.bottom) > 0.5) {
    throw new StepFailure(`The hover row (top ${String(geometry.actions.top)}) is not flush under its message (bottom ${String(geometry.message.bottom)}), so the pointer leaves the message on its way to Copy.`);
  }
  if (geometry.actions.bottom > geometry.next.top + 0.5) {
    throw new StepFailure(`The hover row (bottom ${String(geometry.actions.bottom)}) overlaps the next message (top ${String(geometry.next.top)}).`);
  }
  if (geometry.button.right > geometry.viewportWidth + 0.5 || geometry.button.left < -0.5) {
    throw new StepFailure(`Copy is clipped: ${JSON.stringify(geometry.button)} in a ${String(geometry.viewportWidth)} px frame.`);
  }
  // The compact spacing: 16 px between one's own messages.
  for (const gap of geometry.gaps) {
    if (Math.abs(gap - 16) > 0.5) throw new StepFailure(`The gap between messages is ${String(gap)} px; expected 16.`);
  }
  console.log(`    measured: gap between messages ${geometry.gaps.join(", ")} px; hover row ${String(geometry.actions.top - geometry.message.bottom)} px below its message, ${String(geometry.next.top - geometry.actions.bottom)} px clear of the next; time ${JSON.stringify(geometry.time.text)}`);
  await window.screenshot("01-hover-row-light");

  // Dark: the same hover, after the appearance changed.
  await setAppearance(window, "Dark");
  await hoverElement(window, TRANSCRIPT_FRAME, MESSAGE, 0);
  await waitForShown(window, TRANSCRIPT_FRAME, `${MESSAGE} > ${ROW}`, 0, "the first message's row in dark");
  await window.screenshot("02-hover-row-dark");
  await hoverElement(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable]", 0);
  await waitForShown(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable] > .code-copy-control", 0, "the code block's Copy in dark");
  await window.screenshot("03-code-copy-dark");
  await setAppearance(window, "Light");

  // 3. Copy on the first message: the clipboard holds the message's Markdown, the button shows only its check.
  await hoverElement(window, TRANSCRIPT_FRAME, MESSAGE, 0);
  await waitForShown(window, TRANSCRIPT_FRAME, `${MESSAGE} > ${ROW}`, 0, "the first message's row");
  setSentinel();
  await clickElement(window, TRANSCRIPT_FRAME, MESSAGE_COPY, 0);
  const copiedMessage = await clipboardAfterCopy(window, "the first message");
  if (copiedMessage !== FIRST_MESSAGE) {
    throw new StepFailure(`Copy message wrote ${JSON.stringify(copiedMessage)}; expected ${JSON.stringify(FIRST_MESSAGE)}.`);
  }
  await window.waitUntil("the message's Copy to show its check, without words", () =>
    window.evaluateInFrame(TRANSCRIPT_FRAME, `(() => {
      const button = document.querySelector(${JSON.stringify(MESSAGE_COPY)});
      return button.dataset.peerSpecCopy === "copied" && button.getAttribute("aria-label") === "Copied"
        && getComputedStyle(button.querySelector(".copied-glyph")).display !== "none"
        && getComputedStyle(button.querySelector(".copy-glyph")).display === "none"
        && getComputedStyle(button, "::after").content === "none";
    })()`),
  );
  await window.screenshot("04-message-copied");
  await window.waitUntil("the message's Copy to return to Copy message (within about 1.5 s)", () =>
    window.evaluateInFrame(TRANSCRIPT_FRAME, `(() => {
      const button = document.querySelector(${JSON.stringify(MESSAGE_COPY)});
      return button.dataset.peerSpecCopy === undefined && button.getAttribute("aria-label") === "Copy message";
    })()`),
  { timeout: 4000 });

  // The second message's Markdown (bold, inline code) is copied as written.
  await hoverElement(window, TRANSCRIPT_FRAME, MESSAGE, 1);
  await waitForShown(window, TRANSCRIPT_FRAME, `${MESSAGE} > ${ROW}`, 1, "the second message's row");
  setSentinel();
  await clickElement(window, TRANSCRIPT_FRAME, MESSAGE_COPY, 1);
  const copiedSecond = await clipboardAfterCopy(window, "the second message");
  if (copiedSecond !== SECOND_MESSAGE) {
    throw new StepFailure(`Copy message wrote ${JSON.stringify(copiedSecond)}; expected ${JSON.stringify(SECOND_MESSAGE)}.`);
  }

  // 4. Copy on the code block of the first message: exactly the code, not the message.
  await hoverElement(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable]", 0);
  await waitForShown(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable] > .code-copy-control", 0, "the code block's Copy");
  const codeText = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("pre[data-peer-spec-copyable] > code").textContent`);
  setSentinel();
  await clickElement(window, TRANSCRIPT_FRAME, "pre[data-peer-spec-copyable] > .code-copy-control", 0);
  const copiedCode = await clipboardAfterCopy(window, "the code block");
  if (copiedCode !== codeText) throw new StepFailure(`Copy code wrote ${JSON.stringify(copiedCode)}; the block's text is ${JSON.stringify(codeText)}.`);
  if (copiedCode.replace(/\n$/, "") !== CODE) throw new StepFailure(`Copy code wrote ${JSON.stringify(copiedCode)}; expected ${JSON.stringify(CODE)}.`);
  await window.waitUntil("the code block's Copy to show its check", () =>
    window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("pre[data-peer-spec-copyable] > .code-copy-control").dataset.peerSpecCopy === "copied"`),
  );
  await window.screenshot("05-code-copied");
  console.log(`    code block copied as ${JSON.stringify(copiedCode)}`);

  // 5. A document's code block shows Copy on hover too, and copies exactly its code; no message row.
  await openFixtureDocument(window, "design.md", "E2E-001 Design");
  const DOC_CODE = "pre[data-peer-spec-copyable] > .code-copy-control";
  await frameHasCount(window, READER_FRAME, DOC_CODE, 1);
  const documentRows = await window.evaluateInFrame(READER_FRAME, `document.querySelectorAll(".discussion-message-actions, .message-copy-control").length`);
  if (documentRows !== 0) throw new StepFailure(`The document holds ${String(documentRows)} message Copy controls.`);
  // The Rust block may follow the Mermaid source as a second code block.
  const rustIndex = await window.evaluateInFrame(READER_FRAME, `[...document.querySelectorAll("pre[data-peer-spec-copyable]")].findIndex((pre) => pre.textContent.includes("fn open"))`);
  if (rustIndex < 0) throw new StepFailure("The document has no code block with the Rust example.");
  if ((await opacityOf(window, READER_FRAME, DOC_CODE, rustIndex)) !== 0) throw new StepFailure("The document's code Copy is drawn before any hover.");
  await hoverElement(window, READER_FRAME, "pre[data-peer-spec-copyable]", rustIndex);
  await waitForShown(window, READER_FRAME, DOC_CODE, rustIndex, "the document code block's Copy");
  await window.screenshot("06-document-code-copy");
  const documentCode = await window.evaluateInFrame(READER_FRAME, `document.querySelectorAll("pre[data-peer-spec-copyable] > code")[${String(rustIndex)}].textContent`);
  setSentinel();
  await clickElement(window, READER_FRAME, DOC_CODE, rustIndex);
  const copiedDocument = await clipboardAfterCopy(window, "the document's code block");
  if (copiedDocument !== documentCode) {
    throw new StepFailure(`Copy code wrote ${JSON.stringify(copiedDocument)}; the document block's text is ${JSON.stringify(documentCode)}.`);
  }
  await window.waitUntil("the document code block's Copy to show its check", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelectorAll("pre[data-peer-spec-copyable] > .code-copy-control")[${String(rustIndex)}].dataset.peerSpecCopy === "copied"`),
  );
  await window.screenshot("07-document-code-copied");
}
