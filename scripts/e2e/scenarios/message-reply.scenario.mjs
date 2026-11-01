// SPEC-033 REQ-249 to REQ-252: a selection in a posted agent message shows the bar (also reachable from the
// keyboard); Reply opens the inline box, whose Escape closes only the box; confirming adds a chip to the
// message box, which survives leaving the thread; the sent message shows a quote card that leads back to
// the source message. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { FIELD, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";
import { ANSWER, clearSelection, clickInFrame, EXCERPT, openAnsweredDiscussion, pressUntil, QUESTION, selectInMessage, SELECTION_BAR, waitForBar, waitForNoBar } from "./excerpt-steps.mjs";
import { openDiscussionRow } from "./conversation-steps.mjs";
import { PANEL, PANEL_THREAD, sendButton, showPanelList } from "./fixture-project.mjs";

export const name = "message-reply";
export const description =
  "a selection in an agent message shows the Reply bar (mouse and keyboard); the reply box closes with Escape before anything else; a confirmed reply is a chip that survives leaving the thread; the sent message shows a quote card that reveals the source message; light and dark screenshots";

const BOX = ".excerpt-reply-box";
const BOX_FIELD = `${BOX} textarea`;
const CHIPS = `${PANEL_THREAD} .excerpt-reply-chip`;
const NOTE = "Why is it laid out this way?";
const FOLLOW_UP = "Please say more about this.";


/** The text of the thread's chips, one entry each. */
const chipTexts = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(CHIPS)})].map((chip) => chip.innerText.replace(/\\s+/g, " ").trim())`);

/** How many rows the Discussions panel's list holds (it stays laid out under an open thread). */
const listRowCount = (window) => window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANEL} [role=option]`)}).length`);

/** Fails when Escape in the reply box left a chip, a draft row, a closed thread or a box behind. */
async function expectNothingAdded(window, rowsBefore) {
  const chips = (await chipTexts(window)).length;
  const rows = await listRowCount(window);
  const state = await window.evaluate(`({
    thread: document.querySelector(${JSON.stringify(FIELD)}) !== null,
    box: document.querySelector(${JSON.stringify(BOX)}) !== null,
    inFrame: document.activeElement instanceof HTMLIFrameElement,
  })`);
  if (chips !== 0 || rows !== rowsBefore || !state.thread || state.box) {
    throw new StepFailure(`Escape in the reply box left ${String(chips)} chips, ${String(rows)} list rows (was ${String(rowsBefore)}) and ${JSON.stringify(state)}.`);
  }
}

export async function run(app) {
  const { window } = app;
  await window.emulateViewport(1200, 800);
  await openAnsweredDiscussion(app);

  // The bar over a selection in the agent's answer: Reply and Start a side chat, none for a collapsed selection.
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.screenshot("01-bar-light");
  await clearSelection(window);
  await waitForNoBar(window);

  // Keyboard: Tab from the transcript reaches the bar and Enter opens the reply box.
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.waitUntil("Tab to reach the bar", async () => {
    await window.press("Tab");
    return window.evaluate(`document.activeElement?.closest(${JSON.stringify(SELECTION_BAR)}) !== null`);
  }, { timeout: 5_000 }).catch(() => {
    throw new StepFailure("Tab from the transcript never reached the selection bar.");
  });
  const focused = await window.evaluate(`document.activeElement.textContent.trim()`);
  if (focused !== "Reply") throw new StepFailure(`Tab focused ${JSON.stringify(focused)} first; expected Reply.`);
  await window.press("Enter");
  await window.waitForSelector(BOX_FIELD);
  const box = await window.evaluate(`({
    quote: document.querySelector(${JSON.stringify(`${BOX} .excerpt-reply-quote`)}).textContent,
    focused: document.activeElement === document.querySelector(${JSON.stringify(BOX_FIELD)}),
  })`);
  if (box.quote !== EXCERPT || !box.focused) throw new StepFailure(`The reply box quotes ${JSON.stringify(box.quote)} (field focused: ${String(box.focused)}).`);

  // Escape closes the box first and creates nothing: no chip, no draft row, the thread stays, and the focus is
  // not left in the transcript frame. Once with a note typed, once at once after Reply, before anything is typed.
  const rowsBefore = await listRowCount(window);
  await window.type("a note that is dropped");
  await pressUntil(window, "Escape", "the reply box to close", `document.querySelector(${JSON.stringify(BOX)}) === null`);
  await expectNothingAdded(window, rowsBefore);
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.clickByName("Reply", { role: "button" });
  await window.waitForSelector(BOX_FIELD);
  // The box takes the keyboard focus in the application page, so keys and typing reach its field.
  const focus = await window.evaluate(`({ inField: document.activeElement === document.querySelector(${JSON.stringify(BOX_FIELD)}), inFrame: document.activeElement instanceof HTMLIFrameElement })`);
  if (!focus.inField || focus.inFrame) throw new StepFailure(`After Reply the focus is ${JSON.stringify(focus)}; expected the box's field.`);
  await window.press("Escape");
  await window.waitUntil("the reply box to close", () => window.evaluate(`document.querySelector(${JSON.stringify(BOX)}) === null`));
  await expectNothingAdded(window, rowsBefore);
  // The discussion reopened still has no chip.
  await showPanelList(window);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, ANSWER);
  await new Promise((resolve) => setTimeout(resolve, 500));
  await expectNothingAdded(window, rowsBefore);

  // Mouse: the bar's Reply, a note and Enter add the chip to the message box.
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.clickByName("Reply", { role: "button" });
  await window.waitForSelector(BOX_FIELD);
  await window.screenshot("02-reply-box-light");
  await window.type(NOTE);
  await pressUntil(window, "Enter", "the chip to join the message box", `document.querySelectorAll(${JSON.stringify(CHIPS)}).length === 1`);
  const [chip] = await chipTexts(window);
  if (!chip.includes(EXCERPT) || !chip.includes(NOTE)) throw new StepFailure(`The chip reads ${JSON.stringify(chip)}.`);
  await window.waitUntil("the reply box to close", () => window.evaluate(`document.querySelector(${JSON.stringify(BOX)}) === null`));
  await window.screenshot("03-chip-light");

  // The chip is part of the draft: it survives leaving the thread and coming back.
  await showPanelList(window);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, ANSWER);
  await window.waitUntil("the chip to be back in the message box", async () => (await chipTexts(window)).length === 1);

  // A message of chips alone can be sent: Send is offered with an empty field.
  const send = await sendButton(window, PANEL_THREAD);
  if (send === null || send.disabled) throw new StepFailure(`Send is not offered for a draft of one chip: ${JSON.stringify(send)}.`);

  // Sent with text, the message shows the quote card and the box starts empty again.
  await window.click(FIELD);
  await window.type(FOLLOW_UP);
  await window.waitUntil("Send to be enabled", async () => (await sendButton(window, PANEL_THREAD))?.disabled === false);
  await window.press("Enter");
  await transcriptShows(window, FOLLOW_UP);
  const card = await window.waitUntil("the quote card in the posted message", () =>
    window.evaluateInFrame(TRANSCRIPT, `(() => {
      const card = document.querySelector(".discussion-excerpt-replies .discussion-quote-card");
      return card === null ? null : { text: card.innerText.replace(/\\s+/g, " ").trim(), role: card.getAttribute("role") };
    })()`),
  { timeout: 30_000 });
  if (!card.text.includes(EXCERPT) || card.role !== "button") throw new StepFailure(`The quote card reads ${JSON.stringify(card)}.`);
  const note = await window.evaluateInFrame(TRANSCRIPT, `document.querySelector(".discussion-excerpt-replies").innerText.includes(${JSON.stringify(NOTE)})`);
  if (!note) throw new StepFailure("The posted message does not show the note under its quote card.");
  await window.waitUntil("the message box to start empty", async () => (await chipTexts(window)).length === 0);

  // Clicking the card shows the source message, with the excerpt highlighted there.
  await window.waitUntil("the second answer to be posted", () =>
    window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll("article.discussion-message[id^='message-']").length >= 4`), { timeout: 60_000 });
  await clickInFrame(window, TRANSCRIPT, ".discussion-excerpt-replies .discussion-quote-card");
  await window.waitUntil("the excerpt to be highlighted in the source message", () =>
    window.evaluateInFrame(TRANSCRIPT, `CSS.highlights.size > 0 || document.querySelector(".cited-passage") !== null`), { timeout: 5_000 });
  await window.screenshot("04-revealed-light");

  await window.setAppearance("Dark");
  await window.screenshot("05-quote-card-dark");
  await selectInMessage(window, EXCERPT);
  await waitForBar(window, ["Reply", "Start a side chat"]);
  await window.screenshot("06-bar-dark");
  await clearSelection(window);
  await window.setAppearance("Light");
}
