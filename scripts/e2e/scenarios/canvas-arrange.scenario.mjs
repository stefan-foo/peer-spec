// SPEC-024 T6.5, arranging a canvas (SCN-562, SCN-563 on the canvas-view fixture): dragging a screen
// by its label saves the canvas at once as the person's own change (only the screen's x and y
// change, keys written sorted, one Version history entry); Ctrl+Z restores the bytes and Ctrl+Y
// writes the move again; the corner handle resizes; a click on an element of the selected screen
// picks it and its round handle dropped on another screen adds a step with `"peerspec": {"from":
// "#id"}`, drawn at once; the step's label is edited from its context menu; Set as start moves the
// Start badge; Version history (Ctrl+Shift+H) lists the arrangement; a canvas changed on disk
// refuses the gesture with "The canvas changed; try again" and reads the canvas again. Light and
// dark at 1400 and 900 px. Not covered: a guest (no replica can be joined here).

import { cpSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";
import { chooseMenuEntry } from "./design-steps.mjs";
import { invoke } from "./fake-provider.mjs";
import { openCanvasDocument } from "./canvas-view.scenario.mjs";

export const name = "canvas-arrange";
export const description =
  "arrange a canvas: move by label (only x/y change, sorted keys, one history entry), Undo and Redo, resize, a step from a picked element, edit its label, Set as start, Version history, a stale canvas refused";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "canvas-view");
const CANVAS = "app.canvas";
const STAGE = ".canvas-stage";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const pause = (window, milliseconds) => window.evaluate(`new Promise((resolve) => setTimeout(resolve, ${String(milliseconds)}))`);

/** The window point at the centre of the first element matching `selector`. */
const centreOf = (window, selector) =>
  window.evaluate(`(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (element === null) return null;
    const box = element.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  })()`);

/** Drags with the real mouse from window point `from` to `to` in a few moves. */
async function drag(window, from, to) {
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...from });
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  for (const step of [0.1, 0.3, 0.6, 0.85, 1]) {
    const point = { x: from.x + (to.x - from.x) * step, y: from.y + (to.y - from.y) * step };
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...point, button: "left", buttons: 1 });
  }
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
}

/** Whether every object in `value` has its keys in sorted order (D57). */
function keysSorted(value) {
  if (Array.isArray(value)) return value.every(keysSorted);
  if (value === null || typeof value !== "object") return true;
  const keys = Object.keys(value);
  return keys.every((key, index) => index === 0 || keys[index - 1] < key) && keys.every((key) => keysSorted(value[key]));
}

const nodeOf = (canvas, id) => canvas.nodes.find((node) => node.id === id);

/** Waits until the canvas file differs from `before`, and returns its text. */
async function waitForWrite(window, file, before, what) {
  let text = before;
  await window.waitUntil(what, async () => {
    text = readFileSync(file, "utf8");
    return text !== before;
  }, { timeout: 15_000 });
  return text;
}

/** Waits until the canvas shows the written revision (arranging is no longer waiting for it). */
const waitIdle = (window) =>
  window.waitUntil("the written canvas to be shown", () => window.evaluate(`document.querySelector(".canvas-arrange[data-busy]") === null`), { timeout: 15_000 });

/** Clicks a screen's label, which selects the screen. */
async function selectScreen(window, id) {
  const label = await centreOf(window, `.canvas-screen-label[data-node-id="${id}"]`);
  check(label !== null, `The ${id} screen shows no label.`);
  await window.clickAt(label.x, label.y);
  await window.waitUntil(`${id} to be selected`, () => window.evaluate(`document.querySelector('.canvas-arrange-selected[data-node-id="${id}"]') !== null`));
}

/** The window point of `selector` in screen `id`'s live frame (the frame is scaled with the canvas). */
async function framePoint(window, id, selector) {
  const frameSelector = `.canvas-screen[data-node-id="${id}"] iframe`;
  const inner = await window.evaluateInFrame(frameSelector, `(() => {
    const box = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  })()`);
  const frame = await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(frameSelector)});
    const box = frame.getBoundingClientRect();
    return { left: box.left, top: box.top, scale: box.width / frame.offsetWidth };
  })()`);
  return { x: frame.left + inner.x * frame.scale, y: frame.top + inner.y * frame.scale };
}

/** Gives the canvas the keyboard focus without a click, which a selected screen's frame would take. */
const focusStage = (window) => window.evaluate(`document.querySelector(${JSON.stringify(STAGE)}).focus()`);

/** Opens the canvas at `width` fitted, with the screens shown. */
async function showCanvas(window, width) {
  await window.emulateViewport(width, 800);
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
  await window.waitUntil("the canvas's screens", () => window.evaluate(`document.querySelectorAll(".canvas-screen").length === 6`), { timeout: 20_000 });
  await focusStage(window);
  await window.press("1", { shift: true });
  await pause(window, 800);
}

/** A screenshot with sign-in selected and its title picked, as `appearance` at `width`. */
async function screenshotArranging(window, appearance, width) {
  await showCanvas(window, width);
  await selectScreen(window, "sign-in");
  await window.screenshot(`${appearance}-${String(width)}-selected`);
  const clipped = await window.truncatedTexts(".canvas-bar button");
  check(clipped.length === 0, `The canvas bar cuts off ${JSON.stringify(clipped)} at ${String(width)} px.`);
  check(
    await window.evaluate(`["Undo", "Redo", "More canvas actions"].every((label) => document.querySelector('.canvas-bar button[aria-label="' + label + '"]') !== null)`),
    `The canvas bar lacks Undo, Redo or More canvas actions at ${String(width)} px.`,
  );
  await window.press("Escape");
}

export async function run(app) {
  const { window } = app;
  const specification = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  cpSync(FIXTURE, specification, { recursive: true });
  const file = join(specification, CANVAS);
  const original = readFileSync(file, "utf8");
  await window.emulateViewport(1400, 800);
  await addFixtureProject(app);
  await window.setAppearance("Light");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const spec = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(FIXTURE_SPECIFICATION));
  check(spec !== undefined, "The fixture specification is not in the catalog.");
  const historyOf = () => invoke(window, "version_history", { specification_id: spec.id, relative_path: CANVAS });
  await showCanvas(window, 1400);

  // SCN-562: dragging Welcome by its label writes only its x and y, keys sorted, as one own change.
  const label = await centreOf(window, '.canvas-screen-label[data-node-id="welcome"]');
  await drag(window, label, { x: label.x + 60, y: label.y + 30 });
  const moved = await waitForWrite(window, file, original, "the move to be written");
  const before = JSON.parse(original);
  const after = JSON.parse(moved);
  const welcome = nodeOf(after, "welcome");
  check(welcome.x > nodeOf(before, "welcome").x && welcome.y > nodeOf(before, "welcome").y, `Welcome moved to ${String(welcome.x)}, ${String(welcome.y)}; expected right and down.`);
  const expected = structuredClone(before);
  Object.assign(nodeOf(expected, "welcome"), { x: welcome.x, y: welcome.y });
  check(JSON.stringify(keysSortedCopy(expected)) === JSON.stringify(keysSortedCopy(after)), "The move changed more than Welcome's x and y.");
  check(keysSorted(after), "The written canvas's keys are not sorted.");
  await waitIdle(window);
  // The history entry is appended once the file is in place (design §22): it may follow the reload.
  let firstHistory = await historyOf();
  await window.waitUntil("the move's history entry", async () => {
    firstHistory = await historyOf();
    return firstHistory.entries.length > 0;
  });
  await pause(window, 300);
  firstHistory = await historyOf();
  check(firstHistory.entries.length === 1 && firstHistory.entries[0].kind === "OwnChange", `Version history holds ${JSON.stringify(firstHistory.entries.map((entry) => entry.kind))} after the move; expected one own change.`);
  check(
    await window.evaluate(`(() => {
      const label = document.querySelector('.canvas-screen-label[data-node-id="welcome"]').getBoundingClientRect();
      return Math.abs(label.left + label.width / 2 - ${String(label.x + 60)}) < 40;
    })()`),
    "The moved label is not where it was dropped.",
  );

  // Ctrl+Z restores the bytes; Ctrl+Y writes the move again.
  await window.waitUntil("Undo to be available", () => window.evaluate(`document.querySelector('.canvas-bar button[aria-label="Undo"]')?.disabled === false`));
  await window.press("z", { ctrl: true });
  await window.waitUntil("Undo to restore the bytes", () => readFileSync(file, "utf8") === original, { timeout: 15_000 });
  await waitIdle(window);
  await window.waitUntil("Redo to be available", () => window.evaluate(`document.querySelector('.canvas-bar button[aria-label="Redo"]')?.disabled === false`));
  await window.press("y", { ctrl: true });
  await window.waitUntil("Redo to write the move again", () => readFileSync(file, "utf8") === moved, { timeout: 15_000 });
  await pause(window, 600);

  // The corner handle of the selected screen resizes it.
  await selectScreen(window, "welcome");
  const corner = await centreOf(window, '.canvas-resize-handle[data-node-id="welcome"]');
  check(corner !== null, "The selected screen has no resize handle.");
  await drag(window, corner, { x: corner.x + 30, y: corner.y + 20 });
  const resizedText = await waitForWrite(window, file, moved, "the resize to be written");
  const resized = nodeOf(JSON.parse(resizedText), "welcome");
  check(resized.width > 393 && resized.height > 852 && resized.x === welcome.x, `The resize left Welcome at ${JSON.stringify(resized)}.`);
  await waitIdle(window);

  // SCN-563: a click on Sign in's heading picks it; the round handle dropped on Verify adds a step from
  // #title. A screen runs live (and can be picked in) at a readable size: the Sign in section is shown.
  await window.clickByName("Sections", { role: "button" });
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Sign in");
  await pause(window, 800);
  await selectScreen(window, "sign-in");
  await window
    .waitUntil("Sign in to hold Select", () => window.evaluate(`document.querySelector('.canvas-screen[data-node-id="sign-in"][data-picking] iframe') !== null`), { timeout: 15_000 })
    .catch(async (error) => {
      const screens = await window.evaluate(`[...document.querySelectorAll(".canvas-screen")].map((screen) => [screen.dataset.nodeId, screen.dataset.live, screen.dataset.picking, Math.round(screen.getBoundingClientRect().width)].join(":")).join(" ")`);
      throw new StepFailure(`${error.message} Screens: ${screens}`);
    });
  // A click repeats only when the last one picked nothing: a second click on the picked heading would clear it.
  const picked = () => window.evaluate(`document.querySelector(".canvas-arrange-pick") !== null && document.querySelector(".canvas-step-handle[data-from-element]") !== null`);
  await window.waitUntil("a click to pick the heading", async () => {
    const point = await framePoint(window, "sign-in", "#title");
    await window.clickAt(point.x, point.y);
    await window.waitUntil("the click to pick", picked, { timeout: 2_000 }).catch(() => undefined);
    return picked();
  }, { timeout: 15_000 }).catch(async (error) => {
    await window.screenshot("failed-pick");
    throw error;
  });
  await window.screenshot("01-element-picked");
  const handle = await centreOf(window, ".canvas-step-handle");
  const verify = await centreOf(window, '.canvas-screen[data-node-id="verify"]');
  await drag(window, handle, verify);
  const steppedText = await waitForWrite(window, file, resizedText, "the step to be written").catch(async (error) => {
    // Known intermittent failure (also before T6.6): the press on the handle reaches the sign-in frame
    // element, which the picking click left holding the pointer, so the canvas pans instead.
    await window.screenshot("failed-step");
    throw error;
  });
  const stepped = JSON.parse(steppedText);
  const added = stepped.edges.find((edge) => !before.edges.some((old) => old.id === edge.id));
  check(
    added !== undefined && added.fromNode === "sign-in" && added.toNode === "verify" && added.peerspec?.from === "#title" && added.peerspec.fragile === undefined,
    `The new step is ${JSON.stringify(added)}; expected sign-in → verify from #title.`,
  );
  check(stepped.edges.indexOf(added) === stepped.edges.length - 1, "The new step is not written after the others.");
  await waitIdle(window);
  await window.waitUntil("the new step to be drawn", () => window.evaluate(`document.querySelector('.canvas-step[data-step-id="${added.id}"]') !== null`));
  await window.waitUntil("the new step to start at the heading", () => window.evaluate(`document.querySelector('.canvas-step[data-step-id="${added.id}"] .canvas-step-outline') !== null`), { timeout: 10_000 });
  await window.screenshot("02-step-added");

  // The step's context menu edits its label.
  const stepPoint = await window.evaluate(`(() => {
    const path = document.querySelector('.canvas-step[data-step-id="${added.id}"] .canvas-step-hit');
    const point = path.getPointAtLength(path.getTotalLength() / 2);
    const svg = path.ownerSVGElement.getBoundingClientRect();
    return { x: svg.left + point.x, y: svg.top + point.y };
  })()`);
  await window.rightClickAt(stepPoint.x, stepPoint.y);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Edit label…");
  await window.waitForSelector("dialog[open] input");
  await window.type("Check email");
  await window.press("Enter");
  const labelledText = await waitForWrite(window, file, steppedText, "the label to be written");
  check(JSON.parse(labelledText).edges.find((edge) => edge.id === added.id).label === "Check email", "The step's label was not written.");
  await waitIdle(window);
  await window.waitUntil("the label to be drawn", () => window.evaluate(`[...document.querySelectorAll(".canvas-step-label")].some((label) => label.textContent === "Check email")`));

  // Set as start from Verify's context menu moves the Start badge.
  const verifyNow = await centreOf(window, '.canvas-screen[data-node-id="verify"]');
  await window.rightClickAt(verifyNow.x, verifyNow.y);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Set as start");
  const startText = await waitForWrite(window, file, labelledText, "the start to be written");
  check(JSON.parse(startText).peerspec.start === "verify", "Set as start did not write verify as the start.");
  await waitIdle(window);
  await window.waitUntil("the Start badge on Verify", () => window.evaluate(`document.querySelector('.canvas-screen-label[data-node-id="verify"] .canvas-start-badge') !== null`));

  // Version history lists the arrangements, newest first.
  await focusStage(window);
  await window.press("Escape");
  await window.press("h", { ctrl: true, shift: true });
  await window.waitUntil("the Version history panel", () => window.evaluate(`document.querySelectorAll(".version-panel .version-row").length > 0`), { timeout: 10_000 });
  let history = await historyOf();
  await window.waitUntil("the arrangements' history entries", async () => {
    history = await historyOf();
    return history.entries.length >= 7;
  });
  check(history.entries.length === 7, `Version history holds ${String(history.entries.length)} entries; expected move, undo, redo, resize, step, label and start.`);
  check(history.entries.some((entry) => entry.summary.startsWith("Moved")), `No entry reads "Moved…": ${JSON.stringify(history.entries.map((entry) => entry.summary))}.`);
  await window.screenshot("03-version-history");
  await window.click('.version-panel button[aria-label="Close"]');

  // SCN-562: a canvas changed on disk refuses the gesture and the canvas is read again.
  await focusStage(window);
  await window.press("1", { shift: true });
  await pause(window, 800);
  let refused = false;
  for (let attempt = 1; attempt <= 3 && !refused; attempt += 1) {
    const current = JSON.parse(readFileSync(file, "utf8"));
    nodeOf(current, "payment").x += 7;
    const external = `${JSON.stringify(current, null, 2)}\n`;
    const cart = await centreOf(window, '.canvas-screen-label[data-node-id="cart"]');
    writeFileSync(file, external);
    await drag(window, cart, { x: cart.x + 40, y: cart.y });
    await pause(window, 1500);
    refused = await window.evaluate(`document.body.innerText.includes("The canvas changed; try again")`);
    if (refused) check(readFileSync(file, "utf8") === external, "The refused gesture wrote the canvas.");
  }
  check(refused, "Three gestures on a canvas changed on disk were never refused with “The canvas changed; try again”.");
  await window.screenshot("04-canvas-changed");
  await window.waitUntil("the canvas to be read again", async () => {
    const shown = await window.evaluate(`(() => {
      const stage = document.querySelector(".canvas-stage").getBoundingClientRect();
      const payment = document.querySelector('.canvas-screen[data-node-id="payment"]').getBoundingClientRect();
      const cart = document.querySelector('.canvas-screen[data-node-id="cart"]').getBoundingClientRect();
      return payment.left - cart.left;
    })()`);
    return shown > 0;
  });

  // Light and dark at 1400 and 900 px.
  await screenshotArranging(window, "light", 1400);
  await screenshotArranging(window, "light", 900);
  await window.setAppearance("Dark");
  await screenshotArranging(window, "dark", 1400);
  await screenshotArranging(window, "dark", 900);
  await window.setAppearance("Light");
  await window.emulateViewport(null);
}

/** A copy of `value` with every object's keys sorted, to compare canvases whatever their key order. */
function keysSortedCopy(value) {
  if (Array.isArray(value)) return value.map(keysSortedCopy);
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(Object.keys(value).sort().map((key) => [key, keysSortedCopy(value[key])]));
}
