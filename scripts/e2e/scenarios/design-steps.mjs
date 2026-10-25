// Steps on the design fixture (`scripts/e2e/fixtures/design-project`) that the design scenarios share.

import { cpSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";

// Design scripts run only in a process with PEER_SPEC_DESIGN_SCRIPTS=1 until the hostile-design proof
// passes (SPEC-024 M10, D25). The runner imports every scenario before it launches the first app, and
// an app inherits the runner's environment, so importing these steps turns the switch on for the run.
process.env.PEER_SPEC_DESIGN_SCRIPTS = "1";

const DESIGN_FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "design-project");

/** The design's frame: opaque origin, served by the design protocol. */
export const DESIGN_FRAME = "iframe.design-frame";
/** The design surface and its parts. */
export const DESIGN_SURFACE = ".design-surface";
export const DESIGN_BAR = ".design-bar";
export const DESIGN_BUTTON = ".design-button";
/** The design fixture's path in the specification. */
export const CHECKOUT = "designs/checkout.html";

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
  const switcher = 'button[aria-label="More documents"], button.file-strip-switcher';
  await window.click(switcher);
  await window.waitForSelector('[role="menu"]');
  const point = await window.evaluate(`(() => {
    const entry = [...document.querySelectorAll('[role="menu"] .ps-menu-item')]
      .find((item) => item.textContent.includes(${JSON.stringify(path)}));
    if (entry === undefined) return null;
    const rect = entry.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  if (point === null) throw new StepFailure(`The Documents pop-up lists no ${path}.`);
  await window.clickAt(point.x, point.y);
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

/** The design bar's blocked-requests control text, or null when it is not drawn. */
export function blockedControlText(window) {
  return window.evaluate(`(() => {
    const control = [...document.querySelectorAll(${JSON.stringify(`${DESIGN_BAR} .design-bar-text-button`)})]
      .find((button) => /blocked$/.test(button.textContent));
    return control?.textContent ?? null;
  })()`);
}

/** The listed blocked requests (kind, address, reason), opening the control's popover and closing it again. */
export async function blockedList(window) {
  await window.evaluate(`[...document.querySelectorAll(".design-bar-text-button")].find((button) => /blocked$/.test(button.textContent))?.click()`);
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
