// The specification's two views (desktop/DESIGN.md improvement 67, SPEC-014 T2.2 increment 1):
// Document (the reader at full width) and Discussions (one list of every discussion beside one
// thread, replacing the reader), at 1200 x 800, 1500 x 1000 and 900 x 700.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument, READER_FRAME } from "./fixture-project.mjs";

export const name = "discussions";
export const description =
  "post a block and a specification-wide comment, switch between Document and Discussions, show a block discussion in the document, and check the layouts at three sizes";

const DOCUMENT_VIEW = ".content-view:has(main.reader)";
const DISCUSSIONS_VIEW = ".content-view:has(section.discussions-view)";
const DISCUSSIONS_TAB = ".titlebar-content .titlebar-panel-toggle button";
const READER_SCROLLER = `${DOCUMENT_VIEW} .content-surface-scroller`;

/** Whether the view matching `selector` is the one shown (mounted, not marked inactive). */
const viewShown = (window, selector) =>
  window.evaluate(`(() => {
    const view = document.querySelector(${JSON.stringify(selector)});
    return view !== null && !view.hasAttribute("data-inactive");
  })()`);

/** Whether the sidebar pane is shown (the Discussions view never hides it). */
const sidebarShown = (window) =>
  window.evaluate(`document.getElementById("ps-split-pane-sidebar")?.hidden === false`);

/** Emulates a window of `width` x `height` CSS pixels, so the layout responds as at that size. */
async function viewport(window, width, height) {
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
}

/** Sets the composer inside `scope` to Comment, so posting needs no agent. */
async function chooseComment(window, scope) {
  const set = await window.evaluate(`(() => {
    const select = document.querySelector(${JSON.stringify(`${scope} select[aria-label="Message mode"]`)});
    if (select === null) return false;
    select.value = "comment";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);
  if (!set) throw new StepFailure(`No Message mode pop-up in ${scope}.`);
}

/** Types `text` into the composer inside `scope` and sends it as a comment. */
async function postComment(window, scope, text) {
  await chooseComment(window, scope);
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Waits until the shown thread's transcript frame holds `text`, so a screenshot is not of a thread still loading. */
const transcriptShows = (window, text) =>
  window.waitUntil(`the thread to show ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(
      ".discussions-view-thread iframe.content-surface-frame",
      `document.body.innerText.includes(${JSON.stringify(text)})`,
    ),
  );

/** The reader's scroll position, the reading position the views must keep. */
const readerScrollTop = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(READER_SCROLLER)})?.scrollTop ?? null`);

const RAIL_ENTRY = `${DOCUMENT_VIEW} .discussion-rail-entry`;

/**
 * The discussion rail (desktop/DESIGN.md improvement 71) at the window's current size: the block
 * discussion's entry in the margin, in `mode`, beside the text and level with its block; a click on
 * it opens the card at the block without moving the reading position.
 */
async function checkRail(window, mode, shot) {
  await window.evaluate(`document.querySelector(${JSON.stringify(READER_SCROLLER)}).scrollTop = 0`);
  await window.waitForSelector(RAIL_ENTRY);
  // The rail re-measures its margin after a resize (a ResizeObserver), so wait for the layout to settle.
  await window.waitUntil(`the rail to show ${mode}`, () => window.evaluate(
    `document.querySelector(${JSON.stringify(RAIL_ENTRY)})?.closest(".discussion-rail")?.dataset.mode === ${JSON.stringify(mode)}`,
  ));
  const rail = await window.evaluate(`(() => {
    const entry = document.querySelector(${JSON.stringify(RAIL_ENTRY)});
    const frame = document.querySelector(${JSON.stringify(`${DOCUMENT_VIEW} iframe.content-surface-frame`)});
    return {
      mode: entry.closest(".discussion-rail").dataset.mode,
      left: entry.getBoundingClientRect().left - frame.getBoundingClientRect().left,
      top: entry.getBoundingClientRect().top - frame.getBoundingClientRect().top,
      title: entry.querySelector(".discussion-rail-title")?.textContent ?? null,
    };
  })()`);
  const block = await window.evaluateInFrame(READER_FRAME, `(() => {
    const marker = document.querySelector("button.discussion-marker");
    const text = document.querySelector("p").getBoundingClientRect();
    return { textRight: text.right, markerTop: marker?.getBoundingClientRect().top ?? null };
  })()`);
  if (rail.mode !== mode) throw new StepFailure(`The rail shows ${String(rail.mode)}; expected ${mode}.`);
  if (rail.left < block.textRight) {
    throw new StepFailure(`The rail starts at ${String(rail.left)} px, inside the text ending at ${String(block.textRight)} px.`);
  }
  if (mode === "entries" && rail.title !== "E2E block comment") {
    throw new StepFailure(`The rail entry is titled ${JSON.stringify(rail.title)}.`);
  }
  if (block.markerTop !== null && Math.abs(rail.top - block.markerTop) > 40) {
    throw new StepFailure(`The rail entry is at ${String(rail.top)} px, its block's marker at ${String(block.markerTop)} px.`);
  }
  await window.screenshot(`${shot}-rail`);
  // The same rail in the light appearance (the reader frame follows the root's theme).
  const theme = await window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);
  await window.evaluate(`document.documentElement.dataset.theme = "light"`);
  await new Promise((resolve) => setTimeout(resolve, 400));
  await window.screenshot(`${shot}-rail-light`);
  await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
  await new Promise((resolve) => setTimeout(resolve, 400));
  const before = await readerScrollTop(window);
  await window.click(RAIL_ENTRY);
  await window.waitForSelector(".inline-card .discussion-card-header");
  const pressed = await window.evaluate(`document.querySelector(${JSON.stringify(RAIL_ENTRY)}).getAttribute("aria-pressed")`);
  if (pressed !== "true") throw new StepFailure("The rail entry of the open card is not marked open.");
  const after = await readerScrollTop(window);
  if (Math.abs(after - before) > 1) throw new StepFailure(`Opening from the rail moved the reader from ${String(before)} to ${String(after)}.`);
  await window.screenshot(`${shot}-rail-card`);
  await window.press("Escape");
  await window.waitUntil("the card to close", async () => (await window.evaluate(`document.querySelector(".inline-card") === null`)));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // A block discussion: the renderer's start control on the first block opens a composer card.
  await window.waitUntil("the reader to offer the start control", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("button.discussion-start-control") !== null`),
  );
  const started = await window.evaluateInFrame(
    READER_FRAME,
    `(() => { const control = document.querySelector("button.discussion-start-control"); control?.click(); return control !== null; })()`,
  );
  if (!started) throw new StepFailure("The reader offers no control to start a block discussion.");
  await window.waitForSelector(".inline-card .composer textarea");
  await window.screenshot("00a-new-block-discussion");
  await postComment(window, ".inline-card", "E2E block comment");
  await window.waitForName("Open in Discussions", { role: "button" });
  await window.press("Escape");

  // 1. 1200 x 800, Document: no discussion column beside the reader, the sidebar visible.
  if (!(await viewShown(window, DOCUMENT_VIEW))) throw new StepFailure("Document is not the shown view.");
  if (await viewShown(window, DISCUSSIONS_VIEW)) throw new StepFailure("A discussions view is shown beside the reader.");
  if (!(await sidebarShown(window))) throw new StepFailure("The sidebar is hidden in Document.");
  const prose = await window.evaluateInFrame(READER_FRAME, `document.querySelector("p")?.getBoundingClientRect().width ?? 0`);
  if (prose > 720.5) throw new StepFailure(`The prose column is ${String(prose)} px wide; expected at most 720.`);
  await window.screenshot("01-document");
  // The rail: a narrow margin at 1200 x 800 shows markers only.
  await checkRail(window, "markers", "01b-1200");

  // A reading position to keep: scroll the reader part of the way down.
  await window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)});
    scroller.scrollTop = Math.min(240, scroller.scrollHeight - scroller.clientHeight);
  })()`);
  const position = await readerScrollTop(window);

  // 2. Discussions replaces the reader; a specification-wide comment from the start field.
  await window.click(DISCUSSIONS_TAB);
  await window.waitUntil("the Discussions view to be shown", () => viewShown(window, DISCUSSIONS_VIEW));
  if (await viewShown(window, DOCUMENT_VIEW)) throw new StepFailure("The reader stays visible beside Discussions.");
  if (!(await sidebarShown(window))) throw new StepFailure("The sidebar gave way to Discussions.");
  // The list has read the block discussion before a composer is started: typing into a composer
  // whose saved text is still being read is overwritten by it.
  await window.waitForSelector('.discussions-view .discussion-row[data-scope="Inline"]');
  await window.click(".discussion-start-field");
  await window.waitForSelector(".discussions-view-thread .composer textarea:focus");
  await window.screenshot("00b-new-discussion");
  await postComment(window, ".discussions-view-thread", "E2E specification-wide comment");
  await window.waitForSelector('.discussions-view .discussion-row[data-scope="Global"]');
  const list = await window.evaluate(`({
    headings: [...document.querySelectorAll(".discussions-view .ps-list-heading")].map((heading) => heading.textContent),
    choose: document.body.innerText.includes("Choose a discussion"),
    tabSelected: document.querySelector(${JSON.stringify(DISCUSSIONS_TAB)})?.getAttribute("aria-pressed"),
  })`);
  if (list.choose) throw new StepFailure('The Discussions view shows "Choose a discussion".');
  if (!list.headings.includes("Open")) throw new StepFailure(`The list's groups are ${list.headings.join(", ")}; expected Open.`);
  if (list.tabSelected !== "true") throw new StepFailure("The Discussions tab is not selected in the Discussions view.");
  // The fixture runs no agent, so no discussion asks a Question; "Needs you" is checked only when present.
  if (list.headings.includes("Needs you") && list.headings[0] !== "Needs you") {
    throw new StepFailure(`"Needs you" is not the first group: ${list.headings.join(", ")}.`);
  }
  await transcriptShows(window, "E2E specification-wide comment");
  await window.screenshot("02-discussions");

  // 3. The block row's thread quotes its passage and offers Show in document, which opens its card.
  await window.click('.discussions-view .discussion-row[data-scope="Inline"]');
  await window.waitForSelector(".discussions-view .discussion-passage-quote");
  const location = await window.evaluate(`document.querySelector(".discussions-view .discussion-passage-location")?.textContent ?? ""`);
  if (!/^requirements\.md · Lines? /.test(location)) throw new StepFailure(`The passage location reads ${JSON.stringify(location)}.`);
  await transcriptShows(window, "E2E block comment");
  await window.screenshot("03-block-thread");
  await window.clickByName("Show in document", { role: "button" });
  await window.waitUntil("Document to be shown again", () => viewShown(window, DOCUMENT_VIEW));
  await window.waitForSelector(".inline-card .discussion-card-header");
  const tabAfter = await window.evaluate(`document.querySelector(${JSON.stringify(DISCUSSIONS_TAB)})?.getAttribute("aria-pressed")`);
  if (tabAfter !== "false") throw new StepFailure("The Discussions tab stays selected after Show in document.");
  // A card closed and another opened leave no banner behind (a closed frame's last message is not an error).
  const banners = await window.evaluate(`[...document.querySelectorAll('.ps-notice[role="alert"]')].map((element) => element.textContent)`);
  if (banners.length > 0) throw new StepFailure(`The document shows a notice after Show in document: ${banners.join(" | ")}`);
  await window.screenshot("04-show-in-document");
  await window.press("Escape");

  // 4. Ctrl+Shift+D twice returns the reader to the same position.
  await window.evaluate(`document.querySelector(${JSON.stringify(READER_SCROLLER)}).scrollTop = ${String(position)}`);
  const before = await readerScrollTop(window);
  // Closing the card returned focus to the block's marker in the reader frame; shortcuts are sent from the page.
  await window.focusApplicationPage();
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+D to show Discussions", () => viewShown(window, DISCUSSIONS_VIEW));
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+D to show Document", () => viewShown(window, DOCUMENT_VIEW));
  const after = await readerScrollTop(window);
  if (before === null || after === null || Math.abs(after - before) > 1) {
    throw new StepFailure(`The reader moved from ${String(before)} to ${String(after)} after switching twice.`);
  }

  try {
    // 5. 1500 x 1000: the rail shows the titled entry in the margin; then a wide list, the thread title whole.
    await viewport(window, 1500, 1000);
    await checkRail(window, "entries", "05a-1500");
    await window.focusApplicationPage();
    await window.press("d", { ctrl: true, shift: true });
    await window.waitUntil("the Discussions view", () => viewShown(window, DISCUSSIONS_VIEW));
    const wide = await window.evaluate(`({
      layout: document.querySelector(".discussions-view")?.getAttribute("data-layout"),
      list: document.querySelector(".discussions-view-list")?.getBoundingClientRect().width ?? 0,
    })`);
    if (wide.layout !== "split" || wide.list < 340) {
      throw new StepFailure(`At 1500 px the view is ${String(wide.layout)} with a ${String(wide.list)} px list; expected split, list ≥ 340.`);
    }
    const cut = await window.truncatedTexts(".discussions-view .discussion-title");
    if (cut.length > 0) throw new StepFailure(`The thread title is cut: ${cut.join(", ")}`);
    await window.screenshot("05-discussions-1500");

    // 6. 900 x 700: one column, the list; Enter shows the thread with Back; the sidebar stays.
    await viewport(window, 900, 700);
    await window.waitUntil("one column", async () =>
      (await window.evaluate(`document.querySelector(".discussions-view")?.getAttribute("data-layout")`)) === "single",
    );
    if (!(await sidebarShown(window))) throw new StepFailure("The sidebar gave way to Discussions at 900 px.");
    await window.screenshot("06-discussions-900-list");
    await window.click('.discussions-view [role="listbox"]');
    await window.press("Enter");
    await window.waitForName("Back to list", { role: "button" });
    await window.screenshot("07-discussions-900-thread");
    await window.clickByName("Back to list", { role: "button" });
    await window.waitForSelector('.discussions-view [role="listbox"]');
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }
}
