// SPEC-033 REQ-253 to REQ-257: Start a side chat opens a 320 x 480 card beside the panel whose bottom lines
// up with the panel's; the fake Codex forks the parent's thread for the first side chat and rejects the fork
// for the second, which then starts from the transcript (read from the fake's request log and the store's
// record); the side chat is indented under its parent in the list, closes with the cross and with Escape, is
// never opened by opening the parent, is a column in the expanded browser and a card at the right of a
// discussion window. Needs fake-codex.exe.

import { readFileSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";

import { REPOSITORY } from "../app.mjs";
import { AppWindow, StepFailure } from "../window.mjs";
import { openDiscussionRow, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";
import { ANSWER, centreInFrame, clickInFrame, EXCERPT, openAnsweredDiscussion, QUESTION, selectInMessage, SELECTION_BAR, waitForBar } from "./excerpt-steps.mjs";
import { PANEL, PANEL_THREAD, showPanelList } from "./fixture-project.mjs";
import { discussionWindowTarget, POPOUT_FRAME } from "./people-steps.mjs";

export const name = "side-chat";
export const description =
  "Start a side chat opens a 320 x 480 card bottom-aligned with the panel; the first side chat forks the parent's session and the second, after a rejected fork, starts from the transcript; the list indents it under its parent; the cross and Escape close it and opening the parent never opens it; the expanded browser shows a margin column and a discussion window a card at the right; light and dark screenshots";

const CARD = '[role="region"][aria-label="Side chat"]';
const CARD_FRAME = `${CARD} iframe.content-surface-frame`;
const CARD_FIELD = `${CARD} .composer textarea`;
const LINK = "button.discussion-side-chat";
const FIRST = "What does the overview cover?";
const SECOND = "And what do the other files cover?";

const rectOf = (window, selector) =>
  window.evaluate(`(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (element === null) return null;
    const rect = element.getBoundingClientRect();
    return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom, width: rect.width, height: rect.height };
  })()`);

/** Fails unless `actual` is within `tolerance` of `expected`. */
function near(what, actual, expected, tolerance = 1.5) {
  if (Math.abs(actual - expected) > tolerance) throw new StepFailure(`${what} is ${String(actual)}; expected ${String(expected)} (within ${String(tolerance)}).`);
}

/** The side chat card or column, once shown and no longer sliding in. */
async function shownCard(window, selector = CARD) {
  let previous = null;
  return window.waitUntil("the side chat to be shown and at rest", async () => {
    const rect = await rectOf(window, selector);
    const settled = rect !== null && previous !== null && JSON.stringify(rect) === JSON.stringify(previous);
    previous = rect;
    if (!settled) await new Promise((resolve) => setTimeout(resolve, 150));
    return settled ? rect : null;
  }, { timeout: 20_000 });
}

/** Waits until nothing is shown as a side chat. */
const noCard = (window, description) => window.waitUntil(description, () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`));

/** The requests the fake Codex received, parsed (one JSON line each). */
const received = (path) => readFileSync(path, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));

/** How each side chat's agent context started, oldest first, as the store records it. */
function contextStarts(dataDirectory) {
  const database = new DatabaseSync(join(dataDirectory, "workbench.sqlite"), { readOnly: true });
  try {
    return database.prepare("SELECT context_start, context_start_reason FROM side_chats ORDER BY rowid").all()
      .map((row) => ({ start: row.context_start, reason: row.context_start_reason }));
  } finally {
    database.close();
  }
}

/** Selects the excerpt in the parent's answer and starts a side chat from the bar; returns once its message box has the focus. */
async function startSideChat(window) {
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.clickByName("Start a side chat", { role: "button" });
  await shownCard(window);
  await window.waitUntil("the side chat's message box to have the focus", () => window.evaluate(`document.activeElement === document.querySelector(${JSON.stringify(CARD_FIELD)})`));
}

/** Sends `text` in the shown side chat and waits for the agent's answer in its transcript. */
async function sendInSideChat(window, text) {
  await window.type(text);
  await window.press("Enter");
  await window.waitUntil(`the side chat to show ${JSON.stringify(text)} and its answer`, () =>
    window.evaluateInFrame(CARD_FRAME, `document.body.innerText.includes(${JSON.stringify(text)}) && document.body.innerText.split(${JSON.stringify(ANSWER)}).length > 1`).catch(() => false),
  { timeout: 60_000 });
}

/**
 * Clicks the first side chat link of the transcript `frame` once the frame has stopped moving (the expanded browser
 * lays out in an animation), and again when no side chat showed (the first click can only focus the frame).
 */
async function openLink(window, frame) {
  for (let attempt = 1; ; attempt += 1) {
    let previous = null;
    await window.waitUntil("the transcript frame to be at rest", async () => {
      const rect = await rectOf(window, frame);
      const settled = JSON.stringify(rect) === JSON.stringify(previous);
      previous = rect;
      if (!settled) await new Promise((resolve) => setTimeout(resolve, 150));
      return settled;
    });
    await clickInFrame(window, frame, LINK);
    try {
      await window.waitUntil("the side chat to open", () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) !== null`), { timeout: 2_500 });
      return;
    } catch (error) {
      if (attempt === 3) throw error;
    }
  }
}

/** The side chat rows of the panel's list: title, indent of the title and whether the row follows its parent's. */
const listRows = (window) =>
  window.evaluate(`(() => [...document.querySelectorAll(${JSON.stringify(`${PANEL} [role=option]`)})].map((option) => {
    const row = option.querySelector(".discussion-row");
    const title = option.querySelector(".discussion-row-title");
    return { title: title?.textContent ?? "", depth: row?.dataset.depth ?? null, left: title?.getBoundingClientRect().left ?? 0 };
  }))()`);

export async function run(app) {
  const { window } = app;
  const requestLog = join(app.runDirectory, "requests.jsonl");
  const rejectFile = join(app.runDirectory, "reject-fork");
  writeFileSync(requestLog, "");
  await window.emulateViewport(1200, 800);
  await openAnsweredDiscussion(app, { requests: requestLog, fork: { rejectFile } });

  // An empty side chat is forgotten: Escape in its empty message box closes it and leaves no row behind.
  await startSideChat(window);
  await window.press("Escape");
  await noCard(window, "the empty side chat to close with Escape");

  // The first side chat: a 320 x 480 card, bottom-aligned with the panel, with only Close and the menu in its bar.
  await startSideChat(window);
  const card = await shownCard(window);
  const panel = await rectOf(window, PANEL);
  near("The card's width", card.width, 320);
  near("The card's height", card.height, 480);
  near("The card's bottom", card.bottom, panel.bottom);
  near("The card's gap to the panel", panel.left - card.right, 8);
  const parentComposer = await rectOf(window, `${PANEL_THREAD} .composer`);
  const cardComposer = await rectOf(window, `${CARD} .composer`);
  near("The side chat's message box bottom", cardComposer.bottom, parentComposer.bottom, 2);
  const controls = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${CARD} .discussion-thread-bar button`)})].map((button) => button.getAttribute("aria-label"))`);
  for (const absent of ["Pin panel", "Float panel", "Expand discussion", "Open in window"]) {
    if (controls.includes(absent)) throw new StepFailure(`The side chat's bar offers ${absent}: ${JSON.stringify(controls)}.`);
  }
  if (!controls.includes("Close side chat")) throw new StepFailure(`The side chat's bar has no Close side chat: ${JSON.stringify(controls)}.`);
  await window.screenshot("01-card-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-card-dark");
  // A side chat follows its parent's physical edge while preserving the unsent card.
  const movePanel = async (key) => {
    await window.evaluate(`document.querySelector('${PANEL_THREAD} [data-region-move="panel"]').focus()`);
    await window.press(key);
  };
  await movePanel("ArrowLeft");
  await window.waitForSelector('#shell-panel[data-side="left"]');
  const movedCard = await shownCard(window);
  const movedPanel = await rectOf(window, PANEL);
  near("The left panel's side chat gap", movedCard.left - movedPanel.right, 8);
  near("The left panel's side chat bottom", movedCard.bottom, movedPanel.bottom);
  near("The moved side chat's width", movedCard.width, card.width);
  await window.screenshot("02b-card-beside-left-panel");
  await movePanel("ArrowRight");
  await window.waitForSelector('#shell-panel[data-side="right"]');
  await shownCard(window);
  await window.setAppearance("Light");
  await window.click(CARD_FIELD);

  // It forks the parent's session: the fake saw a thread/fork, and the side chat's turn carries no copy of the parent.
  await sendInSideChat(window, FIRST);
  const first = received(requestLog);
  if (first.filter((request) => request.method === "thread/fork").length !== 1) throw new StepFailure("The first side chat did not send one thread/fork.");
  const firstTurn = first.filter((request) => request.method === "turn/start").find((request) => JSON.stringify(request).includes(FIRST));
  if (firstTurn === undefined) throw new StepFailure("The fake saw no turn for the side chat's first message.");
  if (JSON.stringify(firstTurn).includes(ANSWER)) throw new StepFailure("A forked side chat's first turn carries the parent's answer again.");
  const afterFirst = contextStarts(join(app.runDirectory, "data"));
  if (afterFirst.length !== 1 || afterFirst[0].start !== "forked") throw new StepFailure(`The store records ${JSON.stringify(afterFirst)} for the first side chat.`);
  await window.screenshot("03-first-side-chat");

  // The cross closes it without deleting it; the parent message links to it and the list indents it under the parent.
  await window.clickByName("Close side chat", { role: "button" });
  await noCard(window, "the side chat to close with its cross");
  await window.waitUntil("the parent message to link to the side chat", async () => (await centreInFrame(window, TRANSCRIPT, LINK)) !== null);
  await showPanelList(window);
  const rows = await window.waitUntil("the side chat's row under its parent's", async () => {
    const found = await listRows(window);
    const at = found.findIndex((row) => row.title.includes(QUESTION));
    return at >= 0 && found[at + 1]?.depth === "1" ? { parent: found[at], child: found[at + 1] } : null;
  });
  if (rows.child.left <= rows.parent.left + 4) throw new StepFailure(`The side chat's row is not indented: ${JSON.stringify(rows)}.`);
  const treeLine = await window.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(`${PANEL} .discussion-row[data-depth="1"]`)});
    const line = getComputedStyle(row, "::before");
    // A 1 px border computes to a device pixel (0.8 px at 125 %), so any width counts.
    const drawn = line.content !== "none" && parseFloat(line.borderLeftWidth) > 0 && parseFloat(line.borderBottomWidth) > 0;
    return { drawn, last: row.hasAttribute("data-last-side-chat"), content: line.content, left: line.borderLeftWidth, bottom: line.borderBottomWidth };
  })()`);
  if (!treeLine.drawn || !treeLine.last) throw new StepFailure(`The side chat hangs from no tree line: ${JSON.stringify(treeLine)}.`);
  await window.screenshot("04-list-nested");

  // The parent's chevron hides its side chats and shows them again.
  const DISCLOSURE = `${PANEL} .discussion-row[data-side-chats] .discussion-row-disclosure`;
  await window.click(DISCLOSURE);
  await window.waitUntil("the side chat to fold under its parent", async () => !(await listRows(window)).some((row) => row.depth === "1"));
  await window.screenshot("04b-list-folded");
  await window.click(DISCLOSURE);
  await window.waitUntil("the side chat to show under its parent again", async () => (await listRows(window)).some((row) => row.depth === "1"));

  // Opening the parent never opens its side chat; its link does, and Escape in the card closes it.
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, ANSWER);
  await new Promise((resolve) => setTimeout(resolve, 1_500));
  if ((await rectOf(window, CARD)) !== null) throw new StepFailure("Opening the parent discussion opened its side chat.");
  await clickInFrame(window, TRANSCRIPT, LINK);
  await shownCard(window);
  await window.click(CARD_FIELD);
  await window.press("Escape");
  await noCard(window, "the side chat to close with Escape");
  if (await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) === null`)) throw new StepFailure("Escape in the side chat also left the parent thread.");

  // The second side chat starts from the transcript once the fake rejects the fork.
  writeFileSync(rejectFile, "reject");
  await startSideChat(window);
  await sendInSideChat(window, SECOND);
  const second = received(requestLog);
  if (second.filter((request) => request.method === "thread/fork").length !== 2) throw new StepFailure("The second side chat did not try thread/fork.");
  const secondTurn = second.filter((request) => request.method === "turn/start").find((request) => JSON.stringify(request).includes(SECOND));
  if (secondTurn === undefined || !JSON.stringify(secondTurn).includes(ANSWER)) throw new StepFailure("The transcript start does not carry the parent's answer.");
  const afterSecond = contextStarts(join(app.runDirectory, "data"));
  if (afterSecond.length !== 2 || afterSecond[1].start !== "transcript" || afterSecond[1].reason !== "rejected") {
    throw new StepFailure(`The store records ${JSON.stringify(afterSecond)} after the rejected fork.`);
  }
  await window.screenshot("05-second-side-chat");
  await window.clickByName("Close side chat", { role: "button" });
  await noCard(window, "the second side chat to close");

  // Expanded browser: the side chat is a column in the margin that covers nothing (a wide window; a narrower one
  // would not leave the reading column its minimum and would stack the side chat in place of its parent).
  await window.emulateViewport(1800, 900);
  await window.clickByName("Expand discussion", { role: "button" });
  await window.waitUntil("the thread to expand", () => window.evaluate(`document.querySelector(".shell")?.hasAttribute("data-expanded") === true`));
  await openLink(window, TRANSCRIPT);
  const column = await shownCard(window);
  const isColumn = await window.evaluate(`document.querySelector(${JSON.stringify(`${CARD}`)}).classList.contains("side-chat-column")`);
  if (!isColumn) throw new StepFailure("The expanded browser shows the side chat as a card, not a column.");
  const region = await rectOf(window, ".shell-panel");
  near("The column's width", column.width, 320);
  near("The column's height", column.height, region.height, 4);
  // The discussion list is a column at the panel's right end; the side chat column ends where the thread does.
  const thread = await rectOf(window, PANEL_THREAD);
  near("The column's right edge", column.right, thread.right, 2);
  await window.screenshot("06-column-light");
  // The selection is still shown after the layout change, and its bar follows it into the wider thread.
  await window.waitUntil("the selection bar to follow the selection", async () => {
    const [bar, frame] = await Promise.all([rectOf(window, SELECTION_BAR), rectOf(window, TRANSCRIPT)]);
    return bar !== null && frame !== null && bar.left >= frame.left;
  });
  const composer = await rectOf(window, `${PANEL_THREAD} .composer textarea`);
  if (composer.right > column.left + 1) throw new StepFailure(`The parent's message box (right edge ${String(composer.right)}) runs under the column (left edge ${String(column.left)}).`);
  await window.setAppearance("Dark");
  await window.screenshot("07-column-dark");
  await window.setAppearance("Light");
  await window.click(`${CARD} button[aria-label="Close side chat"]`);
  await noCard(window, "the column to close");
  await window.clickByName("Collapse discussion", { role: "button" });

  // A discussion window: the card floats at the right, 12 px from the edges.
  await window.click(`${PANEL_THREAD} button[aria-label="Discussion actions"]`);
  await window.clickByName("Open in window", { role: "menuitem" });
  const targetId = await window.waitUntil("the discussion window to open", () => discussionWindowTarget(app.connection), { timeout: 30_000 });
  const popout = await AppWindow.attach(app.connection, targetId, join(REPOSITORY, ".build", "e2e", name, "popout"));
  try {
    await popout.waitForSelector(POPOUT_FRAME, { timeout: 30_000 });
    await transcriptInPopout(popout);
    await clickInFrame(popout, POPOUT_FRAME, LINK);
    const windowCard = await shownCard(popout, `${CARD}[data-host="window"]`);
    const size = await popout.evaluate(`({ width: innerWidth, height: innerHeight })`);
    near("The window card's right inset", size.width - windowCard.right, 12);
    near("The window card's bottom inset", size.height - windowCard.bottom, 12);
    await popout.screenshot("08-window-card-light");
  } finally {
    await popout.press("w", { ctrl: true }).catch(() => undefined);
  }
  if (popout.consoleErrors.length > 0) throw new StepFailure(`The discussion window reported errors:\n  ${popout.consoleErrors.join("\n  ")}`);
}

/** Waits until the discussion window's transcript holds the answer and the link to a side chat. */
async function transcriptInPopout(popout) {
  await popout.waitUntil("the discussion window's transcript", () =>
    popout.evaluateInFrame(POPOUT_FRAME, `document.body.innerText.includes(${JSON.stringify(ANSWER)}) && document.querySelector(${JSON.stringify(LINK)}) !== null`).catch(() => false),
  { timeout: 30_000 });
}
