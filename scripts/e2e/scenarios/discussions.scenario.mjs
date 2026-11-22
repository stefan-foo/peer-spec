// The specification's discussions in the Discussions panel beside the document (SPEC-015 DD-01,
// REQ-089): a block comment posted from the pointed composer opens its thread in the panel, a
// specification-wide comment starts from the list, a block row shows its passage in the document,
// and Ctrl+Shift+D hides and shows the panel without moving the reader. discussions-panel covers
// the panel's own navigation and the window sizes.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_LIST,
  PANEL_THREAD,
  PANEL_TOGGLE,
  panelState,
  pinDiscussionsPanel,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
  setRecipient,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "discussions";
export const description =
  "resume and post a specification-wide draft while keeping an inline draft and a reply, open the discussions in the Discussions panel, show a block discussion's passage in the document, and hide and show the panel without moving the reader";

const READER_SCROLLER = "main.reader .content-surface-scroller";
const THREAD_INPUT = `${PANEL_THREAD} .composer textarea`;
const DRAFT_ROWS = `${PANEL_LIST} .discussion-row[data-draft]`;

const savedDraftRow = (window, text) =>
  window.waitUntil(`the list to show the saved draft ${JSON.stringify(text)}`, () =>
    window.evaluate(`[...document.querySelectorAll(${JSON.stringify(DRAFT_ROWS)})].some(
      (row) => row.querySelector(".discussion-row-title")?.textContent === ${JSON.stringify(text)}
        && row.querySelector(".discussion-row-preview")?.textContent === "Draft"
    )`),
  );

const expectComposerText = (window, text) =>
  window.waitUntil(`the thread composer to contain ${JSON.stringify(text)}`, () =>
    window.evaluate(`document.querySelector(${JSON.stringify(THREAD_INPUT)})?.value === ${JSON.stringify(text)}`),
  );

/** Sets the composer inside `scope` to Chat, so posting needs no agent. */
const chooseChat = (window, scope) => setRecipient(window, scope, "chat");

/** Types `text` into the composer inside `scope` and sends it to Chat. */
async function postComment(window, scope, text) {
  await chooseChat(window, scope);
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Waits until the panel's thread transcript holds `text`, so a screenshot is not of a thread still loading. */
const transcriptShows = (window, text) =>
  window.waitUntil(`the thread to show ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(
      `${PANEL_THREAD} iframe.content-surface-frame`,
      `document.body.innerText.includes(${JSON.stringify(text)})`,
    ),
  );

/** The reader's scroll position, the reading position the panel must keep. */
const readerScrollTop = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(READER_SCROLLER)})?.scrollTop ?? null`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  // The panel is checked as a column beside the document; a new data directory starts with it floating.
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // 1. A block discussion: in comment pointer mode a word of the first paragraph opens a composer
  // there (SPEC-015 REQ-090; comment-anywhere covers the modes). Posting closes it and opens the new
  // thread in the panel.
  await pointAtWord(window, "c", "small");
  await window.screenshot("00a-new-block-discussion");
  await postComment(window, POINTED_COMPOSER, "E2E block comment");
  await window.waitUntil("the pointed composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
  await window.waitForSelector(PANEL_THREAD);
  await transcriptShows(window, "E2E block comment");
  const placement = await window.evaluate(`({
    panel: document.querySelector(${JSON.stringify(PANEL)})?.dataset.state,
    navigator: document.getElementById("shell-navigator")?.dataset.state,
    toggle: document.querySelector(${JSON.stringify(PANEL_TOGGLE)})?.getAttribute("aria-pressed"),
    rail: document.querySelector(".discussion-rail, .inline-card") !== null,
  })`);
  if (placement.panel !== "column") throw new StepFailure(`At 1200 px the panel is ${String(placement.panel)}; expected column.`);
  if (placement.navigator !== "column") throw new StepFailure(`At 1200 px the navigator is ${String(placement.navigator)}; expected column.`);
  if (placement.toggle !== "true") throw new StepFailure("The Discussions toggle is not pressed while the panel is shown.");
  if (placement.rail) throw new StepFailure("The document still draws a discussion rail or card.");
  const prose = await window.evaluateInFrame(READER_FRAME, `document.querySelector("p")?.getBoundingClientRect().width ?? 0`);
  if (prose > 720.5) throw new StepFailure(`The prose column is ${String(prose)} px wide; expected at most 720.`);
  await window.screenshot("01-block-thread-in-panel");

  // Leave a reply in the posted thread and a separate unposted comment on another word.
  const reply = "Unsent reply to the block comment";
  const inline = "Unsent inline observation";
  const global = "E2E specification-wide comment";
  await window.click(THREAD_INPUT);
  await window.type(reply);
  await showPanelList(window);
  await pointAtWord(window, "c", "harness");
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type(inline);
  await window.press("Escape");
  await window.waitUntil("the pointed composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
  await window.press("Escape");
  await savedDraftRow(window, inline);

  // The start field resumes the saved specification-wide draft. Once posted it starts a new one.
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${THREAD_INPUT}:focus`);
  await expectComposerText(window, "");
  await window.type(global);
  await showPanelList(window);
  await savedDraftRow(window, global);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${THREAD_INPUT}:focus`);
  await expectComposerText(window, global);
  await window.screenshot("02a-resumed-discussion");
  await chooseChat(window, PANEL_THREAD);
  await window.click(THREAD_INPUT);
  await window.press("Enter");
  await transcriptShows(window, global);
  await showPanelList(window);
  await window.waitForSelector(`${PANEL_LIST} .discussion-row[data-scope="Global"]`);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${THREAD_INPUT}:focus`);
  await expectComposerText(window, "");
  await showPanelList(window);
  await savedDraftRow(window, inline);
  const headings = await window.evaluate(
    `[...document.querySelectorAll(${JSON.stringify(`${PANEL_LIST} .ps-list-heading`)})].map((heading) => heading.textContent)`,
  );
  if (!headings.some((heading) => /^Open( \d+)?$/.test(heading))) throw new StepFailure(`The list's groups are ${headings.join(", ")}; expected Open (with its count).`);
  // The fixture runs no agent, so no discussion asks a Question; "Needs you" is checked only when present.
  if (headings.includes("Needs you") && headings[0] !== "Needs you") {
    throw new StepFailure(`"Needs you" is not the first group: ${headings.join(", ")}.`);
  }
  await window.screenshot("02-discussions-list");

  // 3. A block row opens its thread, quoting its passage, with the document scrolled to it.
  await window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)});
    scroller.scrollTop = scroller.scrollHeight;
  })()`);
  await window.click(`${PANEL_LIST} .discussion-row[data-scope="Inline"]`);
  await window.waitForSelector(`${PANEL_THREAD} .discussion-passage-quote`);
  const location = await window.evaluate(
    `document.querySelector(${JSON.stringify(`${PANEL_THREAD} .discussion-passage-location`)})?.textContent ?? ""`,
  );
  if (!/^requirements\.md · Lines? /.test(location)) throw new StepFailure(`The passage location reads ${JSON.stringify(location)}.`);
  await transcriptShows(window, "E2E block comment");
  await expectComposerText(window, reply);
  // The frame is as tall as its document and the surface scrolls it, so the pin's place in the
  // frame is compared with the part of the frame the scroller shows.
  await window.waitUntil("the reader to show the passage's pin", async () => {
    const markerTop = await window.evaluateInFrame(
      READER_FRAME,
      `document.querySelector("button.discussion-pin")?.getBoundingClientRect().top ?? null`,
    );
    if (markerTop === null) return false;
    return window.evaluate(`(() => {
      const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)}).getBoundingClientRect();
      const frame = document.querySelector(${JSON.stringify(`main.reader ${READER_FRAME}`)}).getBoundingClientRect();
      const top = frame.top + ${String(markerTop)};
      return top >= scroller.top && top < scroller.bottom;
    })()`);
  });
  const banners = await window.evaluate(`[...document.querySelectorAll('.ps-notice[role="alert"]')].map((element) => element.textContent)`);
  if (banners.length > 0) throw new StepFailure(`The window shows a notice after opening the block row: ${banners.join(" | ")}`);
  await window.screenshot("03-block-row-at-passage");

  // 4. Ctrl+Shift+D hides and shows the panel; the reader keeps its position.
  await window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)});
    scroller.scrollTop = Math.min(240, scroller.scrollHeight - scroller.clientHeight);
  })()`);
  const before = await readerScrollTop(window);
  await window.focusApplicationPage();
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+D to hide the panel", async () => (await panelState(window)) === "hidden");
  await window.screenshot("04-panel-hidden");
  await window.press("d", { ctrl: true, shift: true });
  await showDiscussionsPanel(window);
  const after = await readerScrollTop(window);
  if (before === null || after === null || Math.abs(after - before) > 1) {
    throw new StepFailure(`The reader moved from ${String(before)} to ${String(after)} after hiding and showing the panel.`);
  }
}
