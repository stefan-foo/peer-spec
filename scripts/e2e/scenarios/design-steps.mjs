// Steps on the design fixture (`scripts/e2e/fixtures/design-project`) that the design scenarios share.

import { cpSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { chooseDocument } from "./documents-steps.mjs";
import { FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";

const DESIGN_FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "design-project");

/** The design's frame: opaque origin, served by the design protocol. */
export const DESIGN_FRAME = "iframe.design-frame";
/** The design surface and its parts. */
export const DESIGN_SURFACE = ".design-surface";
export const DESIGN_BAR = ".design-bar";
export const DESIGN_BUTTON = ".design-button";
/** The design fixture's path in the specification. */
export const CHECKOUT = "designs/checkout.html";
/** A design that declares no viewport width. */
export const PLAIN = "designs/plain.html";

/**
 * Copies the design fixture into the run's project: `designs/` into the fixture specification and
 * `brand/` at the project's root (the project-level stylesheet), before the project is added.
 */
export function installDesignFixture(projectDirectory) {
  cpSync(join(DESIGN_FIXTURE, "designs"), join(projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs"), { recursive: true });
  cpSync(join(DESIGN_FIXTURE, "brand"), join(projectDirectory, "brand"), { recursive: true });
}

/** Whether the machine can reach the CDN the fixture loads from; checks needing the network are skipped otherwise. */
export async function networkReachable() {
  try {
    const response = await fetch("https://cdnjs.cloudflare.com/ajax/libs/lodash.js/4.17.21/lodash.min.js", {
      method: "HEAD",
      signal: AbortSignal.timeout(5_000),
    });
    return response.ok;
  } catch {
    return false;
  }
}

/**
 * Chooses the visible menu entry whose label is `label` (an entry's name also holds its detail
 * text). The entry is clicked in the page: a menu that has just opened under a window that was
 * resized may still be moving, and a real click at its first position misses.
 */
export async function chooseMenuEntry(window, label) {
  await window.waitUntil(`the menu entry ${JSON.stringify(label)}`, () =>
    window.evaluate(`(() => {
      const entry = [...document.querySelectorAll('[role="menu"] .ps-menu-item')]
        .find((item) => item.querySelector(".ps-menu-label")?.textContent === ${JSON.stringify(label)});
      if (entry === undefined || entry.disabled) return false;
      entry.click();
      return true;
    })()`),
  );
}

/**
 * Selects the fixture specification and opens `path` through the Documents pop-up, then waits for
 * the design to load (its frame exists).
 */
export async function openDesign(window, path = CHECKOUT) {
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await chooseDocument(window, path);
  await window.waitForSelector(DESIGN_FRAME, { timeout: 20_000 });
}

/** Evaluates `expression` in the design's frame. */
export function inDesign(window, expression) {
  return window.evaluateInFrame(DESIGN_FRAME, expression);
}

/** Waits until the design's script ran (its status line says so). */
export async function waitForDesignScript(window) {
  await window.waitUntil("the design's script to run", () =>
    inDesign(window, `document.getElementById("status")?.textContent === "script ran"`),
  { timeout: 20_000 });
}

/** The window coordinates of the centre of the design element `selector`, at the frame's scale. */
export async function designElementPoint(window, selector) {
  const rect = await inDesign(window, `(() => {
    const rect = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect();
    return rect === undefined ? null : { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  })()`);
  if (rect === null) throw new StepFailure(`The design has no ${selector}.`);
  const frame = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(DESIGN_FRAME)}).getBoundingClientRect();
    return { x: rect.left, y: rect.top, scale: rect.width / document.querySelector(${JSON.stringify(DESIGN_FRAME)}).offsetWidth };
  })()`);
  return { x: frame.x + (rect.left + rect.width / 2) * frame.scale, y: frame.y + (rect.top + rect.height / 2) * frame.scale };
}

/** The blocked-requests shield in the design bar (SPEC-024 D66); its label reads "‹n› requests blocked". */
export const BLOCKED_CONTROL = `${DESIGN_BAR} .design-bar-text-button[aria-label$="blocked"]`;

/** The design bar's blocked-requests control label ("5 requests blocked"), or null when it is not drawn. */
export function blockedControlText(window) {
  return window.evaluate(`document.querySelector(${JSON.stringify(BLOCKED_CONTROL)})?.getAttribute("aria-label") ?? null`);
}

/** The listed blocked requests (kind, address, reason), opening the control's popover and closing it again. */
export async function blockedList(window) {
  await window.evaluate(`document.querySelector(${JSON.stringify(BLOCKED_CONTROL)}).click()`);
  await window.waitForSelector(".design-blocked-list");
  const entries = await window.evaluate(`[...document.querySelectorAll(".design-blocked-entry")].map((entry) => ({
    kind: entry.querySelector(".design-blocked-kind").textContent,
    url: entry.querySelector(".design-blocked-url").textContent,
    reason: entry.querySelector(".design-blocked-reason").textContent,
  }))`);
  await window.press("Escape");
  await window.waitUntil("the blocked list to close", () => window.evaluate(`document.querySelector(".design-blocked-list") === null`));
  return entries;
}

/**
 * Clicks the design element `selector` with the real mouse until `done` holds (three tries of three
 * seconds): a click that lands while the frame is still settling after a scroll or a reload can be lost.
 */
export async function clickDesignElementUntil(window, selector, description, done) {
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    // A click that landed but is slow to show its effect is not clicked again.
    if (attempt > 1 && (await done().catch(() => false))) return;
    const point = await designElementPoint(window, selector);
    await window.clickAt(point.x, point.y);
    try {
      await window.waitUntil(description, done, { timeout: 3_000 });
      return;
    } catch (error) {
      if (attempt === 3) throw error;
    }
  }
}

/** The selection fixture's design (`fixtures/design-select`): a button, text, script-made elements and a side panel hidden on phones. */
export const SELECT = "designs/select.html";
const SELECT_FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "design-select");

/** Copies the selection fixture's design into the run's fixture specification, before the project is added. */
export function installSelectFixture(projectDirectory) {
  cpSync(join(SELECT_FIXTURE, "designs"), join(projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs"), { recursive: true });
}

/** The selection dialog, its parts and the tray (SPEC-024 T2.5). */
export const DIALOG = ".design-selection-dialog";
export const DIALOG_FIELD = `${DIALOG} .composer textarea`;
export const TRAY = ".design-tray";

/**
 * Clicks the dialog's field in its empty bottom-right corner. The starters are clickable text in the
 * empty field (SPEC-034 D13), so a click at its centre could choose one instead of focusing the field.
 */
export async function clickDialogField(window) {
  const corner = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(DIALOG_FIELD)}).getBoundingClientRect();
    return { x: rect.right - 10, y: rect.bottom - 6 };
  })()`);
  await window.clickAt(corner.x, corner.y);
}

/** What the dialog's field says while it is empty: its own placeholder, or the first line of the starters it shows with it. */
export const dialogPlaceholder = (window) =>
  window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(DIALOG_FIELD)});
    if (field === null) return null;
    return field.placeholder !== "" ? field.placeholder : (field.parentElement.querySelector(".composer-suggestions-placeholder")?.textContent ?? "");
  })()`);
export const SELECT_TOOL = `${DESIGN_BAR} button[aria-label="Select"]`;

/** Enters design mode with the Design button and waits for the Select tool to be on. */
export async function enterDesignMode(window) {
  await window.click(`${DESIGN_BUTTON} .ps-button`);
  await window.waitUntil("design mode with Select on", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SELECT_TOOL)})?.getAttribute("aria-pressed") === "true"`),
  );
  // The probe has the tool once the frame answered with ready.
  await window.waitUntil("the frame to hold the Select tool", () => inDesign(window, `document.readyState === "complete"`));
}

/** The selection dialog's "…" menu button (Variations, Another place, Component, more requests, Style, Text, Remove). */
export const SELECTION_MENU = `${DIALOG} button[aria-label="More selection actions"]`;

/** Waits for the selected place's request, which opens with the selection and holds the field. */
export async function openDesignRequest(window) {
  await window.waitForSelector(DIALOG);
  await window.waitForSelector(DIALOG_FIELD);
}

/** Opens the dialog's "…" menu and chooses the entry `label`. */
export async function chooseSelectionMenuEntry(window, label) {
  await window.click(SELECTION_MENU);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
}

/**
 * The entries of the dialog's "…" menu (label, disabled, tooltip), opening it and closing it again.
 * The button is clicked in the page: a properties panel that lies over a narrow stage covers part of the dialog.
 */
export async function selectionMenuEntries(window) {
  await window.evaluate(`document.querySelector(${JSON.stringify(SELECTION_MENU)}).click()`);
  await window.waitForSelector('[role="menu"]');
  const entries = await window.evaluate(`[...document.querySelectorAll('[role="menu"] .ps-menu-item')].map((item) => ({
    label: item.querySelector(".ps-menu-label")?.textContent ?? "",
    disabled: item.disabled,
    title: item.title,
  }))`);
  await window.press("Escape");
  await window.waitUntil("the selection menu to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  return entries;
}

/** Clicks a design element and waits for `done`. */
export async function pickElement(window, selector, description, done, { shift = false } = {}) {
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    const point = await designElementPoint(window, selector);
    await window.hoverAt(point.x, point.y);
    await window.clickAt(point.x, point.y, { shift });
    try {
      await window.waitUntil(description, done, { timeout: 4_000 });
      return;
    } catch (error) {
      if (attempt === 3) throw error;
    }
  }
}

/** The Area tool in the design bar (SPEC-024 T4.7). */
export const AREA_TOOL = `${DESIGN_BAR} button[aria-label="Point or area"]`;

/**
 * Drags with the real mouse over the design from `from` to `to`, points in the design's CSS pixels
 * (its viewport), in a few steps, as the Area tool is used.
 */
export async function dragOverDesign(window, from, to, { shift = false } = {}) {
  const frame = await window.evaluate(`(() => {
    const iframe = document.querySelector(${JSON.stringify(DESIGN_FRAME)});
    const rect = iframe.getBoundingClientRect();
    return { x: rect.left, y: rect.top, scale: rect.width / iframe.offsetWidth };
  })()`);
  const at = (point) => ({ x: frame.x + point.x * frame.scale, y: frame.y + point.y * frame.scale });
  const modifiers = shift ? 8 : 0;
  const start = at(from);
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...start, modifiers });
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...start, button: "left", buttons: 1, clickCount: 1, modifiers });
  for (const step of [0.25, 0.5, 0.75, 1]) {
    const point = at({ x: from.x + (to.x - from.x) * step, y: from.y + (to.y - from.y) * step });
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...point, button: "left", buttons: 1, modifiers });
  }
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...at(to), button: "left", buttons: 0, clickCount: 1, modifiers });
}

/** The chips of the tray: number, label and title. */
export const trayChips = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${TRAY} .design-chip`)})].map((chip) => ({
    number: chip.querySelector(".design-chip-number").textContent,
    label: chip.querySelector(".design-chip-label").textContent,
    title: chip.title,
  }))`);

/** The dialog's quote line text, the recipient the send pill names (null while it shows only an initial) and its starters. */
export const dialogState = (window) =>
  window.evaluate(`(() => {
    const dialog = document.querySelector(${JSON.stringify(DIALOG)});
    if (dialog === null) return null;
    const field = dialog.querySelector("textarea");
    return {
      quote: dialog.querySelector(".comment-composer-quote").textContent,
      to: (() => {
        const name = dialog.querySelector(".composer-to-chip .composer-chip-name");
        return name !== null && getComputedStyle(name).display !== "none" ? name.textContent : null;
      })(),
      // What the pill shows of the recipient now, whichever of the name and its short form is displayed.
      toShown: (() => {
        const shown = [".composer-chip-name", ".composer-to-initial"]
          .map((selector) => dialog.querySelector(".composer-to-chip " + selector))
          .find((element) => element !== null && getComputedStyle(element).display !== "none");
        return shown === undefined ? null : shown.textContent;
      })(),
      reason: dialog.querySelector(".design-selection-reason")?.textContent ?? null,
      starters: [...dialog.querySelectorAll(".composer-suggestions [role=option]")].map((option) => option.textContent),
      value: field?.value ?? null,
      focused: field !== null && document.activeElement === field,
    };
  })()`);

/** Whether the dialog and the tray lie inside the window and the dialog does not cover the tray. */
export const layoutProblems = (window) =>
  window.evaluate(`(() => {
    const problems = [];
    const inside = (name, rect) => {
      if (rect.left < -0.5 || rect.top < -0.5 || rect.right > innerWidth + 0.5 || rect.bottom > innerHeight + 0.5) problems.push(name + " leaves the window " + JSON.stringify(rect));
    };
    const dialog = document.querySelector(${JSON.stringify(DIALOG)})?.getBoundingClientRect();
    const tray = document.querySelector(${JSON.stringify(TRAY)})?.getBoundingClientRect();
    if (dialog) inside("dialog", dialog);
    if (tray) inside("tray", tray);
    if (dialog && tray && dialog.left < tray.right && dialog.right > tray.left && dialog.top < tray.bottom && dialog.bottom > tray.top) problems.push("dialog overlaps the tray");
    const stage = document.querySelector(".design-stage")?.getBoundingClientRect();
    if (dialog && stage && (dialog.left < stage.left - 0.5 || dialog.right > stage.right + 0.5 || dialog.top < stage.top - 0.5 || dialog.bottom > stage.bottom + 0.5)) problems.push("dialog leaves the stage");
    return problems;
  })()`);
