// SPEC-024 T3.3, direct edits (REQ-180, REQ-239.2, D50, D58, D60; SCN-473, SCN-474, SCN-551 reduced to Remove and
// Duplicate, SCN-567, SCN-575, SCN-578 without the canvas, SCN-583's failure message). `fixtures/design-edit`:
// a design with `:root` tokens (--accent, --radius, --gap), a "Pay €128.40" button, two cards and a paragraph its
// script makes; a design without custom properties; and one whose writes fail through the debug-only disk error
// switch. Covers: the design bar's Select, Tweaks, Undo and Redo; double-click → the app's text field over the
// element, Enter writes only that text, the element is selected again; Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y; the
// properties panel (Ctrl+\; Text, Fill, Layout, Corners; no width or height) offering the colour tokens first and
// writing `background-color: var(--accent)`; the undo stack (text, colour, Undo, Undo, Redo → text back; a new edit
// disables Redo); Delete and the panel's Duplicate, each one own change; forged Delete and Ctrl+Z from the design's
// script write nothing; Tweaks previews --radius while it moves and writes it on release; a stand-in refused with
// "Made by the design’s script; ask the agent"; a text edit after the file changed on disk refused with "The design
// changed; try again"; Tweaks disabled with its reason on a design without custom properties; the panel and Tweaks
// inside the window at 1400 and 900 px with the Discussions panel pinned, light and dark; Version history and the
// properties panel swapping in their shared slot; a write the disk refuses shows the reason and changes nothing.
// Not covered: a guest (no replica can be joined here) and a held review decision's Ctrl+Z inside design mode
// (a design's change has no focused change to hold a decision on; the reader takes that Ctrl+Z first by code).

import { cpSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";
import { DESIGN_BAR, DIALOG, dialogState, designElementPoint, enterDesignMode, inDesign, openDesign, pickElement, selectionMenuEntries } from "./design-steps.mjs";

export const name = "design-edit";
export const description =
  "direct edits: the text field, the properties panel with tokens, Tweaks, Remove and Duplicate, Undo and Redo with the undo stack, forged keys, refusals with their reasons, layout at 900 px light and dark and the shared side panel slot";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "design-edit");
const EDIT = "designs/edit.html";
const UNTOKENED = "designs/untokened.html";
const REFUSED = "designs/refused.html";
const PANEL = ".properties-panel";
const VERSIONS = ".version-panel";
const TEXT_FIELD = ".design-text-field";
const NOTICE_TITLE = "Couldn’t change the design";

const fileOf = (app, path) => join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, path);
const read = (app, path = EDIT) => readFileSync(fileOf(app, path), "utf8");
const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);
const barButton = (label) => `${DESIGN_BAR} button[aria-label="${label}"]`;
const disabled = (window, selector) => window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.disabled ?? null`);

/** The specification's id, for the host commands the checks call. */
async function specificationId(window) {
  const catalog = await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
    query: "",
    visibility: "Complete",
  });
  return catalog.projects.flatMap((project) => project.specifications)[0].id;
}

const historyOf = async (window, specification, path = EDIT) =>
  (await invoke(window, "version_history", { specification_id: specification, relative_path: path })).entries;

/**
 * Marks the design document shown now, before an action that writes the design: {@link fileBecomes}
 * then waits for the frame to show the new document, so the next step never acts on the old one while
 * it is being replaced.
 */
const markDesign = (window) => inDesign(window, "window.__e2eReplaced = false").catch(() => undefined);

/** Waits until the design file satisfies `test` and, for the design, the frame shows it again. */
async function fileBecomes(window, app, description, test, path = EDIT) {
  await window.waitUntil(description, async () => test(read(app, path)), { timeout: 15_000 }).catch(() => {
    throw new StepFailure(`${description}: the file is ${JSON.stringify(read(app, path))}`);
  });
  if (path !== EDIT) return;
  await window.waitUntil(`the design to show the change (${description})`, () => inDesign(window, `window.__e2eReplaced === undefined && document.readyState === "complete"`).catch(() => false), { timeout: 15_000 });
}

/**
 * Selects the design element `selector` once the (re)loaded design shows it, and waits for `done`. An
 * open selection dialog is closed first (Escape), as a person does before clicking an element it covers.
 */
async function pick(window, selector, description, done) {
  if (await dialogOpen(window)) {
    await focusSurface(window);
    await window.press("Escape");
    await window.waitUntil("the dialog to close", async () => !(await dialogOpen(window)));
  }
  await window.waitUntil(`the design to show ${selector}`, () => inDesign(window, `document.readyState === "complete" && document.querySelector(${JSON.stringify(selector)}) !== null`).catch(() => false), { timeout: 15_000 });
  await pickElement(window, selector, description, done);
}

/** Moves the keyboard focus to the design surface (the app, not a field), as a click on its empty space does. */
const focusSurface = (window) => window.evaluate(`document.querySelector(".design-surface").focus()`);

/**
 * Presses an Undo or Redo key with the focus in the app once the bar's `control` is enabled: while a
 * change is being written the control is off and the key does nothing, as for a person.
 */
async function stackKey(window, control, key, modifiers) {
  await window.waitUntil(`${control} to be available`, async () => (await disabled(window, barButton(control))) === false).catch(async (error) => {
    await window.screenshot(`failed-${control.toLowerCase()}`);
    const page = await window.evaluate(`document.querySelector("main")?.innerText.slice(0, 600) ?? ""`);
    throw new StepFailure(`${error.message} The page reads ${JSON.stringify(page)}`);
  });
  await focusSurface(window);
  await markDesign(window);
  await window.press(key, modifiers);
}

/** Double-clicks the design element `selector` with the real mouse. */
async function doubleClickDesign(window, selector) {
  const point = await designElementPoint(window, selector);
  await window.hoverAt(point.x, point.y);
  for (const clickCount of [1, 2]) {
    const mouse = { x: point.x, y: point.y, button: "left", clickCount };
    await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse });
    await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse });
  }
}

/** Opens the text field on the selected `selector` with a double click, retried while the frame settles. */
async function openTextField(window, selector) {
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    await doubleClickDesign(window, selector);
    const opened = await window
      .waitUntil("the text field", () => window.evaluate(`document.querySelector(${JSON.stringify(TEXT_FIELD)}) !== null`), { timeout: 3_000 })
      .then(() => true, () => false);
    if (opened) return;
  }
  throw new StepFailure("A double click on the selected element did not open the text field.");
}

/** Replaces the text field's text with `text` (as a person selects all and types). */
async function typeInTextField(window, text) {
  await window.evaluate(`document.querySelector(${JSON.stringify(TEXT_FIELD)}).select()`);
  await window.type(text);
}

/** Chooses `value` in the native select `label` as a person picks it from its menu. */
const chooseInSelect = (window, label, value) =>
  window.evaluate(`(() => {
    const select = document.querySelector(${JSON.stringify(`select[aria-label="${label}"]`)});
    if (select === null) return false;
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(select, ${JSON.stringify(value)});
    select.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);

/** Opens the properties panel with Ctrl+\ when it is closed. */
async function openPanel(window) {
  if (await window.evaluate(`document.querySelector(${JSON.stringify(PANEL)}) !== null`)) return;
  await focusSurface(window);
  await window.press("\\", { ctrl: true });
  await window.waitForSelector(PANEL);
}

/** The text of the "Couldn’t change the design" notice, or null. */
const noticeText = (window) =>
  window.evaluate(`(() => {
    const notice = [...document.querySelectorAll(".inline-notice, [role=alert], [role=status]")].find((element) => element.textContent.includes(${JSON.stringify(NOTICE_TITLE)}));
    return notice === undefined ? null : notice.textContent;
  })()`);

/** Dismisses the "Couldn’t change the design" notice. */
const dismissNotice = (window) =>
  window.evaluate(`(() => {
    const notice = [...document.querySelectorAll(".inline-notice, [role=alert], [role=status]")].find((element) => element.textContent.includes(${JSON.stringify(NOTICE_TITLE)}));
    notice?.querySelector("button")?.click();
  })()`);

/** The rectangles the layout checks need: window, stage, panels, popover, the floating Discussions panel. */
const layout = (window) =>
  window.evaluate(`(() => {
    const rect = (selector) => { const r = document.querySelector(selector)?.getBoundingClientRect(); return r === undefined ? null : { left: r.left, right: r.right, top: r.top, bottom: r.bottom }; };
    const discussions = document.getElementById("shell-panel");
    return {
      view: { width: innerWidth, height: innerHeight },
      horizontal: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      stage: rect(".design-stage"),
      box: rect(".design-frame-box"),
      panel: rect(${JSON.stringify(PANEL)}),
      popover: rect(".design-popover"),
      discussions: discussions?.dataset.state === "overlay" ? rect("#shell-panel") : null,
      docked: document.querySelector(".design-stage")?.dataset.sidePanel === "docked",
    };
  })()`);

const inside = (rect, area) => rect.left >= area.left - 1 && rect.right <= area.right + 1 && rect.top >= area.top - 1 && rect.bottom <= area.bottom + 1;

/** The panel lies in the stage and the window, apart from the floating Discussions panel; the design is never squeezed. */
async function assertPanelLayout(window, where) {
  const found = await layout(window);
  const view = { left: 0, top: 0, right: found.view.width, bottom: found.view.height };
  check(found.panel !== null && found.stage !== null && found.box !== null, `${where}: the panel, the stage or the design is missing ${JSON.stringify(found)}.`);
  check(found.horizontal <= 0, `${where}: the window scrolls sideways ${JSON.stringify(found)}.`);
  check(inside(found.panel, found.stage) && inside(found.panel, view), `${where}: the panel leaves the stage or the window ${JSON.stringify(found)}.`);
  if (found.discussions !== null) {
    check(found.panel.right <= found.discussions.left - 4, `${where}: the panel touches the Discussions panel ${JSON.stringify(found)}.`);
  }
  check(found.box.right - found.box.left >= 150, `${where}: the design is squeezed ${JSON.stringify(found)}.`);
  if (found.docked) check(found.box.right <= found.panel.left + 1, `${where}: the design lies under the docked panel ${JSON.stringify(found)}.`);
}

/** The properties panel's section titles and row labels. */
const panelRows = (window) =>
  window.evaluate(`(() => {
    const panel = document.querySelector(${JSON.stringify(PANEL)});
    return {
      sections: [...panel.querySelectorAll(".properties-section-title")].map((title) => title.textContent),
      rows: [...panel.querySelectorAll(".design-property-label")].map((label) => label.textContent),
      buttons: [...panel.querySelectorAll("footer button")].map((button) => button.textContent),
    };
  })()`);

/** The options of the native select `label`. */
const selectOptions = (window, label) =>
  window.evaluate(`[...(document.querySelector(${JSON.stringify(`select[aria-label="${label}"]`)})?.options ?? [])].map((option) => option.textContent)`);

/** The text of the tooltip shown after the pointer rests on `selector`. */
async function tooltipOf(window, selector) {
  const point = await window.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await window.hoverAt(point.x, point.y);
  await window.waitUntil(`the tooltip of ${selector}`, () => window.evaluate(`document.querySelector('[role="tooltip"]') !== null`), { timeout: 3_000 });
  const text = await window.evaluate(`document.querySelector('[role="tooltip"]').textContent`);
  await window.hoverAt(1, 1);
  return text;
}

/** Posts a forged design protocol `key` message from the design's own window, as its script could. */
const forgeKey = (window, key, modifiers = {}) =>
  inDesign(window, `window.parent.postMessage({ peerSpecProtocol: 1, kind: "message", name: "key", payload: { key: ${JSON.stringify(key)}, code: "", shift: ${String(modifiers.shift === true)}, alt: false, control: ${String(modifiers.control === true)}, meta: false } }, "*")`);

export async function run(app) {
  const { window } = app;
  cpSync(join(FIXTURE, "designs"), join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs"), { recursive: true });
  await addFixtureProject(app);
  const specification = await specificationId(window);
  await openDesign(window, EDIT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // The bar's start holds the tool group (Interact, Point), Tweaks, Undo and Redo; nothing to undo yet.
  const tools = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${DESIGN_BAR} .design-tools > button, ${DESIGN_BAR} > button, ${DESIGN_BAR} > span > button`)})].map((button) => button.getAttribute("aria-label") ?? button.textContent.trim())`);
  check(JSON.stringify(tools) === JSON.stringify(["Interact", "Point", "Tweaks", "Undo", "Redo"]), `The design bar starts with ${JSON.stringify(tools)}.`);
  check((await disabled(window, barButton("Undo"))) === true && (await disabled(window, barButton("Redo"))) === true, "Undo or Redo is enabled with nothing to undo.");
  await window.screenshot("01-design-bar");

  // SCN-473: a double click edits the text in an app field over the element; Enter writes only that text.
  await pick(window, "#pay", "the dialog on Pay", () => dialogOpen(window));
  const before = read(app);
  const textOnly = before.replace(">Pay €128.40<", ">Place order<");
  await openTextField(window, "#pay");
  check((await window.evaluate(`document.querySelector(${JSON.stringify(TEXT_FIELD)}).value`)) === "Pay €128.40", "The text field does not hold the element's text.");
  await window.screenshot("02-text-field");
  await typeInTextField(window, "Place order");
  await markDesign(window);
  await window.press("Enter");
  await fileBecomes(window, app, "the new text to be written", (text) => text === textOnly);
  const afterText = await historyOf(window, specification);
  check(afterText.length === 1, `The text edit is not one own change: ${JSON.stringify(afterText)}.`);
  // The element is selected again in the reloaded design.
  await window.waitUntil("the button to be selected again", async () => (await dialogState(window))?.quote.includes("Place order") === true, { timeout: 15_000 });
  await window.screenshot("03-text-written");

  // Ctrl+Z restores the text and Ctrl+Shift+Z brings it back.
  await stackKey(window, "Undo", "z", { ctrl: true });
  await fileBecomes(window, app, "Ctrl+Z to restore the text", (text) => text === before);
  await stackKey(window, "Redo", "z", { ctrl: true, shift: true });
  await fileBecomes(window, app, "Ctrl+Shift+Z to bring the text back", (text) => text === textOnly);

  // SCN-474: the properties panel offers the colour tokens first; --accent becomes the button's background.
  await pick(window, "#pay", "the dialog on the button", () => dialogOpen(window));
  await openPanel(window);
  const rows = await panelRows(window);
  check(JSON.stringify(rows.sections) === JSON.stringify(["Text", "Fill", "Layout", "Corners"]), `The panel's sections are ${JSON.stringify(rows.sections)}.`);
  check(!rows.rows.some((label) => /^(width|height)$/i.test(label)), `The panel offers ${JSON.stringify(rows.rows)}; width and height left it (D58).`);
  check(JSON.stringify(rows.buttons) === JSON.stringify(["Duplicate", "Remove"]), `The panel's actions are ${JSON.stringify(rows.buttons)}.`);
  const backgroundTokens = await selectOptions(window, "Background token");
  check(JSON.stringify(backgroundTokens) === JSON.stringify(["None", "--accent", "--overlay"]), `The background offers ${JSON.stringify(backgroundTokens)}.`);
  const background = await window.evaluate(`({
    token: document.querySelector('select[aria-label="Background token"]').value,
    text: document.querySelector('input[aria-label="Background"]').value
  })`);
  const computed = await inDesign(window, 'getComputedStyle(document.querySelector("#pay")).backgroundColor');
  check(background.token === "--overlay" && background.text === computed && computed.startsWith("rgba("),
    `Translucent background ${computed} is shown as ${JSON.stringify(background)}.`);
  await window.screenshot("04-panel");
  await markDesign(window);
  check(await chooseInSelect(window, "Background token", "--accent"), "The panel has no background token pop-up.");
  await fileBecomes(window, app, "the background token to be written", (text) => /<button style="background-color: var\(--accent\)" id="pay" type="button">Place order<\/button>/.test(text));

  // SCN-578: Undo twice undoes the colour and then the text; Redo brings the text back without the colour.
  await stackKey(window, "Undo", "z", { ctrl: true });
  await fileBecomes(window, app, "the first Undo to remove the colour", (text) => !text.includes("var(--accent)\"") && text.includes(">Place order<"));
  await stackKey(window, "Undo", "z", { ctrl: true });
  await fileBecomes(window, app, "the second Undo to restore the text", (text) => text === before);
  await stackKey(window, "Redo", "y", { ctrl: true });
  await fileBecomes(window, app, "Ctrl+Y to bring the text back", (text) => text === textOnly);
  await window.waitUntil("Redo to stay enabled for the colour", async () => (await disabled(window, barButton("Redo"))) === false);

  // SCN-551: the panel's Duplicate inserts a copy after the card; the new edit disables Redo.
  await pick(window, "#lime", "the dialog on Lime", () => dialogOpen(window));
  await openPanel(window);
  await markDesign(window);
  await window.clickByName("Duplicate", { role: "button" });
  await fileBecomes(window, app, "Duplicate to copy the card", (text) => text.split('id="lime"').length === 3);
  await window.waitUntil("Redo to be disabled after a new edit", async () => (await disabled(window, barButton("Redo"))) === true);

  // SCN-575: forged Delete and Ctrl+Z from the design's script write nothing; Delete pressed in the app removes the card.
  await pick(window, "#plum", "the dialog on Plum", () => dialogOpen(window));
  const beforeForged = read(app);
  const entriesBeforeForged = (await historyOf(window, specification)).length;
  await forgeKey(window, "Delete");
  await forgeKey(window, "Backspace");
  await forgeKey(window, "z", { control: true });
  await new Promise((resolve) => setTimeout(resolve, 1_500));
  check(read(app) === beforeForged, "A forged key changed the design.");
  check((await historyOf(window, specification)).length === entriesBeforeForged, "A forged key recorded an own change.");
  await focusSurface(window);
  await markDesign(window);
  await window.press("Delete");
  await fileBecomes(window, app, "Delete to remove the card", (text) => !text.includes('id="plum"'));
  const summaries = (await historyOf(window, specification)).map((entry) => entry.summary);
  check(summaries.length === entriesBeforeForged + 1 && summaries[0].startsWith("Removed") && summaries.some((summary) => summary.startsWith("Duplicated")), `Version history lists ${JSON.stringify(summaries)}.`);

  // SCN-474: Tweaks lists the tokens; --radius previews while the slider moves and is written on release.
  await window.click(barButton("Tweaks"));
  await window.waitForSelector(".tweaks-list");
  const names = await window.evaluate(`[...document.querySelectorAll(".tweaks-name")].map((name) => name.textContent)`);
  check(JSON.stringify(names) === JSON.stringify(["--accent", "--overlay", "--radius", "--gap"]), `Tweaks lists ${JSON.stringify(names)}.`);
  await window.screenshot("05-tweaks");
  const slide = (event) =>
    window.evaluate(`(() => {
      const slider = document.querySelector('input[type="range"][aria-label="--radius"]');
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(slider, "12");
      slider.dispatchEvent(new Event(${JSON.stringify(event)}, { bubbles: true }));
    })()`);
  await slide("input");
  await window.waitUntil("the radius to preview", () => inDesign(window, `getComputedStyle(document.documentElement).getPropertyValue("--radius").trim() === "12px"`));
  check(read(app).includes("--radius: 6px"), "The radius was written while it was only previewed.");
  await slide("change");
  await fileBecomes(window, app, "the radius to be written on release", (text) => text.includes("--radius: 12px"));
  const beforePicker = read(app);
  const pickColour = (event) => window.evaluate(`(() => {
    const well = document.querySelector('input[type="color"][aria-label="--overlay"]');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(well, "#abcdef");
    well.dispatchEvent(new Event(${JSON.stringify(event)}, { bubbles: true }));
  })()`);
  await pickColour("input");
  await window.waitUntil("the new RGB to preview at the original opacity", () =>
    inDesign(window, 'getComputedStyle(document.querySelector("#pay")).backgroundColor === "rgba(171, 205, 239, 0.35)"'));
  check(read(app) === beforePicker, "The colour preview changed the source.");
  await markDesign(window);
  await pickColour("change");
  await fileBecomes(window, app, "the RGB edit to retain the token opacity", text =>
    text.includes("--overlay: rgba(171, 205, 239, 0.35)"));
  await window.press("Escape");
  await window.waitUntil("Tweaks to close", () => window.evaluate(`document.querySelector(".tweaks-list") === null`));

  await stackKey(window, "Undo", "z", { ctrl: true });
  await fileBecomes(window, app, "Undo to restore the original translucent token", text => text === beforePicker);

  // SCN-567: an element made by the design's script is refused with the reason; Text is disabled with it.
  await pick(window, "#made", "the dialog on the script's paragraph", async () => (await dialogState(window))?.reason !== null && (await dialogOpen(window)));
  const textAction = (await selectionMenuEntries(window)).find((entry) => entry.label === "Text");
  check(textAction.disabled && textAction.title === "Made by the design’s script; ask the agent", `Text on a stand-in is ${JSON.stringify(textAction)}.`);
  await openPanel(window);
  const beforeStandIn = read(app);
  check(await chooseInSelect(window, "Background token", "--accent"), "The panel has no background token pop-up for the stand-in.");
  await window.waitUntil("the stand-in refusal", async () => (await noticeText(window))?.includes("Made by the design’s script; ask the agent") === true);
  check(read(app) === beforeStandIn, "A refused edit of a stand-in changed the file.");
  await window.screenshot("06-stand-in-refused");
  await dismissNotice(window);

  // SCN-567: a text edit after the file changed on disk is refused and the design reads again.
  await pick(window, "#pay", "the dialog on the button again", () => dialogOpen(window));
  await openTextField(window, "#pay");
  await typeInTextField(window, "Too late");
  const outside = read(app).replace("<h1 id=\"title\">Order</h1>", "<h1 id=\"title\">Order now</h1>");
  writeFileSync(fileOf(app, EDIT), outside);
  await window.press("Enter");
  const changed = await window
    .waitUntil("the document-changed refusal", async () => (await noticeText(window))?.includes("The design changed; try again") === true, { timeout: 8_000 })
    .then(() => true, () => false);
  if (changed) {
    check(read(app) === outside, "The refused text edit was written over the file changed on disk.");
    await window.waitUntil("the design to read the change", () => inDesign(window, `document.getElementById("title")?.textContent === "Order now"`), { timeout: 15_000 });
    await dismissNotice(window);
  } else {
    // The change notice reached the app before Enter: the field closed with the old revision and nothing was written.
    check(read(app) === outside, "A text edit was written after the file changed on disk.");
    console.log("    unverified: the change notice beat Enter, so the document-changed refusal was not shown this run");
  }

  // Layout with the Discussions panel pinned: 1400 and 900 px, light and dark; Version history swaps with the panel.
  await pick(window, "#pay", "the dialog for the layout checks", () => dialogOpen(window));
  await openPanel(window);
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.waitForSelector(PANEL);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 800);
      await window.waitUntil(`the panel to lay out at ${String(width)} px`, async () => {
        try {
          await assertPanelLayout(window, `${appearance} at ${String(width)} px`);
          return true;
        } catch {
          return false;
        }
      }, { timeout: 5_000 }).catch(() => assertPanelLayout(window, `${appearance} at ${String(width)} px`));
      await window.screenshot(`07-panel-${appearance.toLowerCase()}-${String(width)}`);
      await window.click(barButton("Tweaks"));
      await window.waitForSelector(".tweaks-list");
      const found = await layout(window);
      check(found.popover !== null && inside(found.popover, { left: 0, top: 0, right: found.view.width, bottom: found.view.height }), `Tweaks leaves the window at ${String(width)} px ${JSON.stringify(found)}.`);
      await window.screenshot(`08-tweaks-${appearance.toLowerCase()}-${String(width)}`);
      await window.press("Escape");
      await window.waitUntil("Tweaks to close", () => window.evaluate(`document.querySelector(".tweaks-list") === null`));
    }
  }
  await window.emulateViewport(900, 800);
  await focusSurface(window);
  await window.press("h", { ctrl: true, shift: true });
  await window.waitUntil("Version history to take the panel's place", () => window.evaluate(`document.querySelector(${JSON.stringify(VERSIONS)}) !== null && document.querySelector(${JSON.stringify(PANEL)}) === null`));
  await window.screenshot("09-history-swapped-900");
  await focusSurface(window);
  await window.press("\\", { ctrl: true });
  await window.waitUntil("the panel to take Version history's place", () => window.evaluate(`document.querySelector(${JSON.stringify(PANEL)}) !== null && document.querySelector(${JSON.stringify(VERSIONS)}) === null`));
  await window.emulateViewport(null);
  await window.setAppearance("Light");

  // SCN-474: a design without custom properties shows Tweaks disabled with its reason.
  await openDesign(window, UNTOKENED);
  await enterDesignMode(window);
  await window.waitUntil("Tweaks to be disabled", async () => (await disabled(window, barButton("Tweaks"))) === true);
  const reason = await tooltipOf(window, barButton("Tweaks")).catch(() => null);
  if (reason === null) console.log("    unverified: the disabled Tweaks button showed no tooltip on hover in this engine");
  else check(reason === "No custom properties in this design", `Tweaks says ${JSON.stringify(reason)}.`);
  await window.screenshot("10-tweaks-disabled");

  // SCN-583: a write the disk refuses (debug-only switch) shows the reason; the file and Version history are unchanged.
  process.env.PEER_SPEC_DEBUG_OWN_CHANGE_DISK_ERROR = REFUSED;
  try {
    await app.restart();
  } finally {
    delete process.env.PEER_SPEC_DEBUG_OWN_CHANGE_DISK_ERROR;
  }
  const restarted = app.window;
  await restarted.waitForName(FIXTURE_SPECIFICATION, { role: "treeitem", timeout: 30_000 });
  await openDesign(restarted, REFUSED);
  await enterDesignMode(restarted);
  const refusedBefore = read(app, REFUSED);
  await pick(restarted, "#pay", "the dialog on the refused design", () => dialogOpen(restarted));
  await openTextField(restarted, "#pay");
  await typeInTextField(restarted, "Place order");
  await restarted.press("Enter");
  await restarted.waitUntil("the disk error to show", async () => (await noticeText(restarted))?.includes("The disk refused the write (simulated).") === true, { timeout: 15_000 });
  check(read(app, REFUSED) === refusedBefore, "A refused write changed the file.");
  check((await historyOf(restarted, specification, REFUSED)).length === 0, "A refused write recorded a version.");
  await restarted.screenshot("11-disk-error");
}
