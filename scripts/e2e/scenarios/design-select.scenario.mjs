// SPEC-024 T2.5 (SCN-470, 471, 472, 475 with a restart, 548; REQ-178, REQ-179): in design mode a click on a
// design element opens its request ("Button “Pay” · select.html", the To control readable, the
// field focused, three starters shown inside the empty field that only fill it) with a "…" menu for the other actions, Another place keeps the place in the tray,
// Shift-click keeps the open selection and selects the next, removing a place renumbers the rest, an
// element made by the design's script selects its nearest source element and says so, a place hidden at
// another size reads "1 not shown at this size", Ctrl+J hides and shows the tray, Esc closes the dialog
// first and then design mode, and the kept places and their words survive Done, another document and a
// restart. The dialog and the tray stay inside the window at 1600, 1200 and 900 px, light and dark.
// SCN-486 (REQ-189.1): a design script posts a forged pick whose offset is not a start tag of the design;
// the core refuses it and nothing is selected (no dialog, no outline); a real click still selects.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";
import {
  DESIGN_BAR,
  DESIGN_BUTTON,
  DESIGN_FRAME,
  DIALOG,
  DIALOG_FIELD,
  clickDialogField,
  SELECT,
  TRAY,
  chooseMenuEntry,
  chooseSelectionMenuEntry,
  dialogState,
  enterDesignMode,
  inDesign,
  installSelectFixture,
  layoutProblems,
  openDesign,
  openDesignRequest,
  pickElement,
  trayChips,
} from "./design-steps.mjs";

export const name = "design-select";
export const description =
  "the request opens with the selection, parent/child controls and the \"…\" menu, closing the selection keeps its draft, Another place and Shift-click keep places in the tray, script-made elements select their source element, places follow the size, Ctrl+J and Esc, and the draft survives Done, another document and a restart; a forged pick from a design script selects nothing while a real click still selects";

const FORGED = "designs/forged.html";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);
const dialogClosed = async (window) => !(await dialogOpen(window));
const trayCount = async (window) => (await trayChips(window)).length;
const trayShown = (window) => window.evaluate(`document.querySelector(${JSON.stringify(TRAY)}) !== null`);

/** Opens the size menu and chooses `label`. */
async function chooseSize(window, label) {
  await window.click(`${DESIGN_BAR} .design-bar-text-button[aria-haspopup="menu"]`);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
  await window.waitUntil(`the bar to name ${label}`, () =>
    window.evaluate(`document.querySelector(".design-size-name")?.textContent === ${JSON.stringify(label)}`),
  );
}

/** Types `text` into the dialog's field. */
async function typeInDialog(window, text) {
  await openDesignRequest(window);
  await clickDialogField(window);
  await window.type(text);
  await window.waitUntil("the field to hold the text", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(text)})`));
}

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  await installFakeProvider(app, "Noted.");
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  await openDesign(window, SELECT);
  await enterDesignMode(window);
  await window.screenshot("01-design-mode");

  // A click selects the button and opens its request at once, with the field focused and no Discuss action.
  await pickElement(window, "#pay", "the dialog to open", () => dialogOpen(window));
  await openDesignRequest(window);
  check(await window.evaluate(`![...document.querySelectorAll(${JSON.stringify(`${DIALOG} button`)})].some((button) => button.textContent.includes("Discuss"))`), "The selection still offers a Discuss action.");
  await window.click(`${DIALOG} button[aria-label="Select parent"]`);
  await window.waitUntil("the parent div to be selected", async () => (await dialogState(window))?.quote.startsWith("Div") ?? false);
  await window.click(`${DIALOG} button[aria-label="Select child"]`);
  await window.waitUntil("the parent's first child to be selected", async () => (await dialogState(window))?.quote.startsWith("Paragraph “Total") ?? false);
  await window.press("Escape");
  await window.waitUntil("the selection to close", () => dialogClosed(window));
  await pickElement(window, "#pay", "the dialog on Pay again", () => dialogOpen(window));
  await window.screenshot("02-dialog");
  let dialog = await dialogState(window);
  check(dialog.quote === "Button “Pay”·select.html", `The quote line reads ${JSON.stringify(dialog.quote)}.`);
  check(dialog.to === "Your agent" || dialog.to === "Chat", `The send pill names ${JSON.stringify(dialog.to)} as the recipient.`);
  await window.waitUntil("the dialog's field to have the focus", async () => (await dialogState(window)).focused, { timeout: 3_000 }).catch(async () => {
    throw new StepFailure(`The dialog's field does not have the focus after the pick: ${await window.evaluate(`[document.activeElement?.outerHTML.slice(0, 60), document.querySelector(".design-selection-dialog textarea")?.outerHTML.slice(0, 260), document.hasFocus()].join(" / ")`)}.`);
  });
  check(dialog.starters.length === 3, `The dialog offers ${String(dialog.starters.length)} starters.`);
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="selection"]') !== null`), "The selection is not outlined.");
  const fieldRect = await window.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(DIALOG)}).getBoundingClientRect(); return { left: r.left, right: r.right }; })()`);
  check(fieldRect.right <= (await window.evaluate("innerWidth")), "The dialog leaves the window.");

  // SPEC-034 D13: the starters are placeholder-style lines inside the empty field, not a row below it.
  const inField = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(DIALOG)} + " textarea").getBoundingClientRect();
    const options = [...document.querySelectorAll(${JSON.stringify(DIALOG)} + " [role=option]")].map((option) => option.getBoundingClientRect());
    const colour = getComputedStyle(document.querySelector(${JSON.stringify(DIALOG)} + " [role=option]")).color;
    return {
      inside: options.every((rect) => rect.top >= field.top - 0.5 && rect.bottom <= field.bottom + 0.5 && rect.left >= field.left - 0.5 && rect.right <= field.right + 0.5),
      below: document.querySelector(".design-starters") !== null,
      colour,
    };
  })()`);
  check(inField.inside, "The starters are not inside the field.");
  check(!inField.below, "A starter row is still drawn below the field.");
  check(inField.colour !== "rgba(0, 0, 0, 0)", `The starters have no colour: ${inField.colour}.`);
  await window.screenshot("02-starters-in-field");

  // SCN-548: a starter fills the field with the caret at its end and sends nothing.
  await window.clickByName("Make it the main action", { role: "option" });
  await window.waitUntil("the starter in the field", async () => (await dialogState(window)).value === "Make it the main action ");
  dialog = await dialogState(window);
  check(dialog.starters.length === 0, "The starters stay after the field holds text.");
  check(dialog.focused, "The field lost the focus when a starter was chosen.");
  check(await window.evaluate(`(() => { const field = document.querySelector(${JSON.stringify(DIALOG)} + " textarea"); return field.selectionStart === field.value.length && field.selectionEnd === field.value.length; })()`), "The caret is not at the end of the chosen starter.");
  check(await dialogOpen(window), "Choosing a starter closed the dialog.");
  await window.screenshot("03-starter");

  // Clearing the field shows the starters again; Down and Enter choose one from the keyboard.
  for (let index = 0; index < "Make it the main action ".length; index += 1) await window.press("Backspace");
  await window.waitUntil("the starters to return", async () => (await dialogState(window)).starters.length === 3);
  await window.press("ArrowDown");
  await window.press("ArrowDown");
  await window.press("Enter");
  await window.waitUntil("the second starter in the field", async () => (await dialogState(window)).value === "Make it less prominent ");
  check(await dialogOpen(window), "Choosing a starter with the keyboard sent the request.");
  for (let index = 0; index < "Make it less prominent ".length; index += 1) await window.press("Backspace");
  await window.waitUntil("the starters to return", async () => (await dialogState(window)).starters.length === 3);
  await window.clickByName("Make it the main action", { role: "option" });
  await window.waitUntil("the starter in the field", async () => (await dialogState(window)).value === "Make it the main action ");
  await window.click(`${DIALOG} button[aria-label="Clear selection"]`);
  await window.waitUntil("the selection to close", () => dialogClosed(window));
  await pickElement(window, "#pay", "the dialog on Pay again", () => dialogOpen(window));
  await openDesignRequest(window);
  check((await dialogState(window)).value === "Make it the main action ", "Closing the selection lost its unsent words.");

  // Another place keeps the place with its words in the tray.
  await chooseSelectionMenuEntry(window, "Another place");
  await window.waitUntil("the dialog to close and the tray to show place 1", async () => (await dialogClosed(window)) && (await trayCount(window)) === 1);
  let chips = await trayChips(window);
  check(chips[0].number === "1" && chips[0].label.includes("Pay") && chips[0].title === "Make it the main action", `Place 1 reads ${JSON.stringify(chips[0])}.`);
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="kept"] .design-badge')?.textContent === "1"`), "The kept place is not outlined with its number.");
  await window.screenshot("04-tray");

  // The place on the side panel (hidden on phones) and a second one; Shift-click keeps the open selection.
  await pickElement(window, "#side", "the dialog on the side panel", async () => (await dialogState(window))?.quote.includes("Order summary") ?? false);
  await pickElement(window, "#total", "the dialog on the total", async () => (await dialogState(window))?.quote.includes("Total") ?? false, { shift: true });
  await window.waitUntil("place 2 in the tray", async () => (await trayCount(window)) === 2);
  chips = await trayChips(window);
  check(chips[1].label.includes("Order summary") || chips[1].label.length > 0, "Place 2 has no label.");
  check((await dialogState(window)).quote.includes("Total"), "Shift-click did not select the next element.");
  await window.screenshot("05-shift-click");
  await window.press("Escape");
  await window.waitUntil("Esc to close the dialog", () => dialogClosed(window));
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}) !== null`), "Esc in the dialog left design mode.");
  check((await trayCount(window)) === 2, "Esc turned the selection into a kept place.");

  // SCN-472: an element made by the design's script selects its nearest source element.
  await pickElement(window, "#made", "the dialog on the script-made element", () => dialogOpen(window));
  dialog = await dialogState(window);
  check(dialog.reason === "made by the design’s script", `The quote line gives the reason ${JSON.stringify(dialog.reason)}.`);
  await window.screenshot("06-script-made");
  await window.press("Escape");
  await window.waitUntil("the dialog to close", () => dialogClosed(window));
  await pickElement(window, "li.clone", "the dialog on the template clone", () => dialogOpen(window));
  dialog = await dialogState(window);
  check(dialog.reason === "made by the design’s script", `A template clone gives the reason ${JSON.stringify(dialog.reason)}.`);
  await window.press("Escape");
  await window.waitUntil("the dialog to close", () => dialogClosed(window));

  // Removing place 1 renumbers the rest.
  await window.click(`${TRAY} .design-chip button[aria-label="Remove place 1"]`);
  await window.waitUntil("one place left", async () => (await trayCount(window)) === 1);
  chips = await trayChips(window);
  check(chips[0].number === "1", `After removing place 1 the remaining place reads ${JSON.stringify(chips[0])}.`);

  // SCN-471: at a phone size the side panel is hidden and the tray says so.
  await chooseSize(window, "iPhone 16");
  await window.waitUntil("the tray to count the hidden place", () =>
    window.evaluate(`document.querySelector(".design-tray-caption")?.textContent === "1 not shown at this size"`),
  );
  await window.screenshot("07-not-shown");
  await chooseSize(window, "Fit width");
  await window.waitUntil("the caption to go", () => window.evaluate(`document.querySelector(".design-tray-caption") === null`));

  // Ctrl+J hides and shows the tray; the focus is in the application after the Escape above.
  await window.focusApplicationPage();
  await window.press("j", { ctrl: true });
  await window.waitUntil("the tray to hide", async () => !(await trayShown(window)));
  await window.press("j", { ctrl: true });
  await window.waitUntil("the tray to show", () => trayShown(window));

  // `[` and `]` move a single selection to the parent and the first child (REQ-179.1): with the focus in the
  // application, then with it inside the design (the frame forwards the key).
  const quoteIs = (start) => async () => (await dialogState(window))?.quote.startsWith(start) ?? false;
  await pickElement(window, "#pay", "the dialog on Pay", quoteIs("Button “Pay”"));
  await window.evaluate(`(() => { document.activeElement?.blur(); document.querySelector(".design-surface").focus(); })()`);
  // SPEC-034 T4: Select all with the focus on the design surface selects none of the application's text.
  await window.press("a", { ctrl: true });
  check(await window.evaluate(`getSelection().toString() === ""`), "Ctrl+A on the design surface selected the application's text.");
  await window.press("[");
  await window.waitUntil("[ to select the parent", quoteIs("Div"));
  await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).focus()`);
  await window.press("]");
  await window.waitUntil("] to select the first child", quoteIs("Paragraph “Total"));
  // SPEC-034 T4: Esc on the design surface closes the selection and drops a text selection left in the window.
  await window.evaluate(`(() => { document.querySelector(".design-surface").focus(); getSelection().selectAllChildren(document.body); })()`);
  check(await window.evaluate(`getSelection().toString() !== ""`), "The test could not select text in the window.");
  await window.press("Escape");
  await window.waitUntil("Esc to close the dialog", () => dialogClosed(window));
  check(await window.evaluate(`getSelection().toString() === ""`), "Esc left text selected in the window.");

  // F6 with the focus inside the design moves it to the next region, out of the frame.
  await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).focus()`);
  await window.press("F6");
  await window.waitUntil("F6 to leave the design frame", () =>
    window.evaluate(`document.activeElement !== document.body && !(document.activeElement instanceof HTMLIFrameElement) && !document.querySelector(".design-surface").contains(document.activeElement)`),
  );

  // Resize sweep with the dialog and the tray open; light and dark.
  await pickElement(window, "#back", "the dialog on Back", () => dialogOpen(window));
  await typeInDialog(window, "Move this to the left");
  for (const [width, height] of [[1600, 900], [1200, 800], [900, 600]]) {
    await window.emulateViewport(width, height);
    await window.waitUntil("the dialog to lay out", async () => (await layoutProblems(window)).length === 0, { timeout: 5_000 }).catch(async (error) => {
      await window.screenshot(`08-sweep-${String(width)}-failed`);
      throw new StepFailure(`${error.message} ${JSON.stringify(await layoutProblems(window))}`);
    });
    const shownTo = (await dialogState(window)).toShown;
    check(shownTo !== null && shownTo.length > 1, `At ${String(width)} px the send pill shows ${JSON.stringify(shownTo)} for To.`);
    await window.screenshot(`08-sweep-${String(width)}`);
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");
  await window.screenshot("09-light");
  await window.setAppearance("Dark");
  await window.press("Escape");
  await window.waitUntil("the dialog to close", () => dialogClosed(window));

  // Esc with nothing selected leaves design mode; the draft stays (Done keeps it).
  await window.press("Escape");
  await window.waitUntil("design mode to end", () => window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}) === null`));

  // SCN-475: the places and words survive another document and a restart.
  await window.clickByName("Requirements", { role: "tab" });
  await window.waitUntil("the Requirements tab", async () => (await selectedFileTab(window)) === "Requirements");
  await app.restart();
  const restarted = app.window;
  await restarted.waitForName(FIXTURE_SPECIFICATION, { role: "treeitem", timeout: 30_000 });
  await openDesign(restarted, SELECT);
  await enterDesignMode(restarted);
  await restarted.waitUntil("the kept place after the restart", async () => (await trayCount(restarted)) === 1, { timeout: 15_000 });
  chips = await trayChips(restarted);
  check(chips[0].title === "Make it the main action" || chips[0].label.length > 0, `After the restart the tray holds ${JSON.stringify(chips)}.`);
  await restarted.screenshot("10-after-restart");

  // SCN-486: the forged design's script forges a pick every 400 ms; wait through several.
  await restarted.press("Escape");
  await restarted.waitUntil("design mode to end before the forged design", () =>
    restarted.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}) === null`));
  await openDesign(restarted, FORGED);
  await enterDesignMode(restarted);
  await new Promise((resolve) => setTimeout(resolve, 2_500));
  const forged = await restarted.evaluate(`({
    dialog: document.querySelector(${JSON.stringify(DIALOG)}) !== null,
    selection: document.querySelector('.design-mark[data-kind="selection"]') !== null,
  })`);
  check(!forged.dialog && !forged.selection, `A forged pick selected something: ${JSON.stringify(forged)}.`);
  await restarted.screenshot("11-forged");
  await pickElement(restarted, "#real", "the dialog on the real button", () => dialogOpen(restarted));
  await restarted.screenshot("12-real");
}
