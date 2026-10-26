// SPEC-024 T6.6, adding to a canvas (SCN-566, the empty-canvas part of SCN-586; the canvas-view fixture): the
// canvas bar's Add menu lists New screen…, Section and Existing HTML file…. New screen… with Welcome selected
// opens the Design a screen composer, whose turn names the canvas and the screen beside; the agent (fake-codex)
// writes screens/paused.html and adds its node to the canvas. The result shows on the canvas with Before | After
// (the new screen outlined "New" on After, absent on Before), Section and Existing HTML file… wait for the
// decision, and Keep writes both files and the new screen stays. Add ▸ Section writes a section in free space;
// Add ▸ Existing HTML file… lists the designs not on the canvas and adds the chosen one. An empty canvas shows
// "Add a screen" at its centre, which opens the Design a screen composer. Light and dark at 1400 and 900 px
// with the result shown. Needs the fake-codex binary.

import { cpSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { sendMessage } from "./conversation-steps.mjs";
import { chooseMenuEntry } from "./design-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, PANEL_THREAD, PANEL_TOGGLE, panelState, recipient, selectedFileTab } from "./fixture-project.mjs";
import { openCanvasDocument } from "./canvas-view.scenario.mjs";

export const name = "canvas-add";
export const description =
  "the canvas Add menu: New screen… asks your agent and its result shows with Before | After until Keep adds the screen; Section; Existing HTML file…; an empty canvas offers Add a screen";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "canvas-view");
const CANVAS = "app.canvas";
const EMPTY = "empty.canvas";
const NEW_SCREEN = "screens/paused.html";
const EXTRA = "screens/extra.html";
const STAGE = ".canvas-stage";
const BAR = ".design-result-bar";
const ADD_MENU = '[role="menu"][aria-label="Add"]';

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (window, milliseconds) => window.evaluate(`new Promise((resolve) => setTimeout(resolve, ${String(milliseconds)}))`);

/** A screen of the fixture's look with `title`. */
const screen = (title) => `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=393" />
    <title>${title}</title>
    <link rel="stylesheet" href="screen.css" />
  </head>
  <body>
    <h1 id="title">${title}</h1>
    <p>Your delivery is paused until you choose a new day.</p>
    <button id="resume" class="primary" type="button">Resume delivery</button>
  </body>
</html>
`;

/** The canvas with a node for the new screen at the right of everything, as the agent writes it. */
function canvasWithNewScreen(original) {
  const canvas = JSON.parse(original);
  canvas.nodes.push({ file: NEW_SCREEN, height: 852, id: "paused", type: "file", width: 393, x: 2240, y: 80 });
  return `${JSON.stringify(canvas, null, 2)}\n`;
}

/** The `turn/start` requests the fake received. */
const turnStarts = (requests) =>
  existsSync(requests) ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')) : [];

const focusStage = (window) => window.evaluate(`document.querySelector(${JSON.stringify(STAGE)}).focus()`);

/** Fits the canvas in its room. */
async function fit(window) {
  await focusStage(window);
  await window.press("1", { shift: true });
  await pause(window, 800);
}

/** Opens `path` and waits for its stage. */
async function showCanvas(window, path) {
  await openCanvasDocument(window, path);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
}

/** The Add menu's entries: label, whether off and its reason. Opens the menu when it is closed. */
async function addMenu(window) {
  if (!(await window.evaluate(`document.querySelector(${JSON.stringify(ADD_MENU)}) !== null`))) {
    await window.evaluate(`[...document.querySelectorAll('.canvas-bar button[aria-haspopup="menu"]')].find((button) => button.textContent.trim() === "Add").click()`);
    await window.waitForSelector(ADD_MENU);
  }
  return window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${ADD_MENU} .ps-menu-item`)})].map((item) => ({
    label: item.querySelector(".ps-menu-label")?.textContent ?? "",
    disabled: item.disabled,
    title: item.title,
  }))`);
}

/** The result bar: its label, its sides control and its buttons; `null` when none is drawn. */
const shownBar = (window) =>
  window.evaluate(`(() => {
    const bar = document.querySelector(${JSON.stringify(BAR)});
    if (bar === null) return null;
    const rect = bar.getBoundingClientRect();
    const stage = document.querySelector(${JSON.stringify(STAGE)}).getBoundingClientRect();
    return {
      label: bar.getAttribute("aria-label"),
      sides: [...bar.querySelectorAll('[role="radiogroup"] [role="radio"]')].map((radio) => radio.textContent.trim() + (radio.getAttribute("aria-checked") === "true" ? "*" : "")),
      buttons: [...bar.querySelectorAll(':scope > button, :scope button:not([role="radio"])')].map((button) => button.textContent.trim() || button.getAttribute("aria-label")),
      inside: rect.left >= stage.left && rect.top >= stage.top && rect.right <= stage.right && rect.bottom <= stage.bottom,
    };
  })()`);

/** Waits for the result bar with Before | After and its decisions. */
const waitForResult = (window, description) =>
  window.waitUntil(description, async () => {
    const bar = await shownBar(window);
    if (bar === null || bar.sides.length !== 2) return null;
    return ["Discard", "Try again", "Changes"].every((label) => bar.buttons.includes(label)) && bar.buttons.some((label) => label.startsWith("Keep")) ? bar : null;
  }, { timeout: 60_000 });

/** Clicks the result bar's `side`, and waits for it to be checked. */
async function chooseSide(window, side) {
  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${BAR} [role="radio"]`)})].find((radio) => radio.textContent.trim() === ${JSON.stringify(side)}).click()`);
  await window.waitUntil(`${side} to be shown`, async () => (await shownBar(window))?.sides.includes(`${side}*`) ?? false);
}

const hasNode = (window, id) => window.evaluate(`document.querySelector('.canvas-screen[data-node-id="${id}"], .canvas-stand-in[data-node-id="${id}"]') !== null`);
const newMarks = (window) => window.evaluate(`document.querySelectorAll('.canvas-result-mark[data-kind="new"]').length`);

/** Hides the Discussions panel the request opened over the canvas. */
async function hidePanel(window) {
  if ((await panelState(window)) === "hidden") return;
  await window.click(PANEL_TOGGLE);
  await window.waitUntil("the panel to hide", async () => (await panelState(window)) === "hidden");
}

/** Waits until the canvas file differs from `before`, and returns it parsed with its text. */
async function waitForWrite(window, file, before, what) {
  let text = before;
  await window.waitUntil(what, () => {
    text = readFileSync(file, "utf8");
    return text !== before;
  }, { timeout: 15_000 });
  return { text, canvas: JSON.parse(text) };
}

const waitIdle = (window) =>
  window.waitUntil("the written canvas to be shown", () => window.evaluate(`document.querySelector(".canvas-arrange[data-busy]") === null`), { timeout: 15_000 });

/** Whether two boxes overlap. */
const overlaps = (a, b) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** Screenshots of the shown result at 1400 and 900 px, light and dark. */
async function shotsAtSizes(window, label) {
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await pause(window, 400);
      await fit(window);
      const bar = await waitForResult(window, `the result bar at ${String(width)} px`);
      check(bar.inside, `The result bar leaves the canvas at ${String(width)} px.`);
      const clipped = await window.truncatedTexts(`.canvas-bar button, ${BAR} button`);
      check(clipped.length === 0, `The bars cut off ${JSON.stringify(clipped)} at ${String(width)} px.`);
      await window.screenshot(`${label}-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(1400, 820);
  await window.setAppearance("Light");
}

export async function run(app) {
  const { window } = app;
  const specification = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  cpSync(FIXTURE, specification, { recursive: true });
  writeFileSync(join(specification, EXTRA), screen("Delivery options"));
  writeFileSync(join(specification, EMPTY), `{"edges": [], "nodes": []}\n`);
  const file = join(specification, CANVAS);
  const original = readFileSync(file, "utf8");
  const agentCanvas = canvasWithNewScreen(original);
  const paused = screen("Delivery paused");
  await window.emulateViewport(1400, 820);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Added the paused delivery screen beside Welcome.", {
    requests,
    workspaceSteps: [{ write: { path: NEW_SCREEN, contents: paused } }, { write: { path: CANVAS, contents: agentCanvas } }],
  });
  await invoke(window, "save_design_look_again", { preference: { look_again: false } });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  await window.setAppearance("Light");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await showCanvas(window, CANVAS);
  await window.waitUntil("the canvas's screens", () => window.evaluate(`document.querySelectorAll(".canvas-screen").length === 6`), { timeout: 20_000 });
  await fit(window);

  // REQ-237.1: Add lists New screen…, Section and Existing HTML file…, all on.
  let entries = await addMenu(window);
  check(
    JSON.stringify(entries.map((entry) => entry.label)) === JSON.stringify(["New screen…", "Section", "Existing HTML file…"]),
    `The Add menu reads ${JSON.stringify(entries)}.`,
  );
  check(entries.every((entry) => !entry.disabled), `An Add entry is off on an own canvas: ${JSON.stringify(entries)}.`);
  await window.screenshot("01-add-menu");
  await window.press("Escape");

  // SCN-566: New screen… with Welcome selected asks your agent for a screen beside it.
  const welcomeLabel = await window.evaluate(`(() => { const box = document.querySelector('.canvas-screen-label[data-node-id="welcome"]').getBoundingClientRect(); return { x: box.left + box.width / 2, y: box.top + box.height / 2 }; })()`);
  await window.clickAt(welcomeLabel.x, welcomeLabel.y);
  await window.waitUntil("Welcome to be selected", () => window.evaluate(`document.querySelector('.canvas-arrange-selected[data-node-id="welcome"]') !== null`));
  await addMenu(window);
  await chooseMenuEntry(window, "New screen…");
  const field = `${PANEL_THREAD} .composer textarea`;
  await window.waitForSelector(field, { timeout: 20_000 });
  await window.waitUntil("the Design a screen composer", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)})?.querySelector(".discussion-title")?.textContent === "Design a screen"`), { timeout: 10_000 });
  await window.waitUntil("the composer to send to your agent", async () => (await recipient(window, PANEL_THREAD)) === "own_agent");
  await window.screenshot("02-new-screen-composer");
  await sendMessage(window, "A screen for a paused delivery");
  const turn = await window.waitUntil("the agent's turn", () => turnStarts(requests)[0] ?? null, { timeout: 60_000 });
  check(turn.includes("peerspec_design_request") && turn.includes(CANVAS), "The turn does not carry a design request naming the canvas.");
  check(/beside[^,]*welcome/.test(turn), "The turn does not name Welcome as the screen beside.");
  await hidePanel(window);

  // REQ-238: the result shows on the canvas with Before | After; After outlines the new screen as New.
  await fit(window);
  const bar = await waitForResult(window, "the canvas result's bar");
  check(bar.label === "Your agent’s result" && bar.sides.join() === "Before,After*", `The result bar reads ${JSON.stringify(bar)}.`);
  await window.waitUntil("the new screen on After", async () => (await hasNode(window, "paused")) && (await newMarks(window)) === 1, { timeout: 20_000 });
  check(readFileSync(file, "utf8") === original && !existsSync(join(specification, NEW_SCREEN)), "Showing the result changed the files.");
  await window.screenshot("03-result-after");
  await chooseSide(window, "Before");
  await window.waitUntil("the saved canvas on Before", async () => !(await hasNode(window, "paused")) && (await newMarks(window)) === 0, { timeout: 10_000 });
  await window.screenshot("04-result-before");
  await chooseSide(window, "After");
  await window.waitUntil("the new screen on After again", () => hasNode(window, "paused"), { timeout: 10_000 });

  // While the result changes the canvas file, Section and Existing HTML file… wait for the decision.
  entries = await addMenu(window);
  const waiting = entries.filter((entry) => entry.label !== "New screen…");
  check(
    waiting.every((entry) => entry.disabled && entry.title === "Keep or discard the result first"),
    `Section and Existing HTML file… read ${JSON.stringify(waiting)} while the result shows.`,
  );
  await window.press("Escape");
  await shotsAtSizes(window, "05-result");

  // Keep writes both files; the bar leaves and the new screen stays.
  await window.waitUntil("Keep on the result bar", () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${BAR} button`)})].find((candidate) => candidate.textContent.trim() === "Keep" && !candidate.disabled);
      button?.click();
      return button !== undefined;
    })()`), { timeout: 20_000 });
  await window.waitUntil("the kept files on disk", () => readFileSync(file, "utf8") === agentCanvas && existsSync(join(specification, NEW_SCREEN)), { timeout: 30_000 });
  await window.waitUntil("the bar to leave", async () => (await shownBar(window)) === null, { timeout: 20_000 });
  await window.waitUntil("the kept screen on the canvas", async () => (await hasNode(window, "paused")) && (await newMarks(window)) === 0, { timeout: 20_000 });
  await fit(window);
  await window.screenshot("06-kept");

  // REQ-237.2: Add ▸ Section writes a section in free space.
  await focusStage(window);
  await window.press("Escape");
  await addMenu(window);
  await chooseMenuEntry(window, "Section");
  const sectioned = await waitForWrite(window, file, agentCanvas, "the section to be written");
  const before = JSON.parse(agentCanvas);
  const section = sectioned.canvas.nodes.find((node) => !before.nodes.some((old) => old.id === node.id));
  check(section?.type === "group" && section.label === "Section 3", `The added node is ${JSON.stringify(section)}; expected a group "Section 3".`);
  const clash = before.nodes.find((node) => overlaps(node, section));
  check(clash === undefined, `The new section overlaps ${clash?.id}.`);
  await waitIdle(window);
  await window.screenshot("07-section");

  // REQ-237.4: Add ▸ Existing HTML file… lists the designs not on the canvas and adds the chosen one.
  await addMenu(window);
  await chooseMenuEntry(window, "Existing HTML file…");
  await window.waitForSelector("dialog[open] .canvas-existing-list", { timeout: 5_000 });
  const listed = await window.evaluate(`[...document.querySelectorAll('dialog[open] .canvas-existing-list [role="option"]')].map((row) => row.textContent)`);
  check(listed.some((row) => row.includes("extra.html")), `The dialog lists ${JSON.stringify(listed)}; expected extra.html.`);
  check(!listed.some((row) => /welcome\.html|paused\.html/.test(row)), `The dialog lists designs already on the canvas: ${JSON.stringify(listed)}.`);
  await window.screenshot("08-existing-dialog");
  await window.evaluate(`[...document.querySelectorAll('dialog[open] .canvas-existing-list [role="option"]')].find((row) => row.textContent.includes("extra.html")).click()`);
  await window.evaluate(`[...document.querySelectorAll("dialog[open] .dialog-actions button")].find((button) => button.textContent.trim() === "Add").click()`);
  const added = await waitForWrite(window, file, sectioned.text, "the existing screen to be written");
  const extraNode = added.canvas.nodes.find((node) => node.file === EXTRA);
  check(extraNode !== undefined && extraNode.type === "file", `The canvas holds no node for ${EXTRA}.`);
  const within = (inner, outer) => inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.width <= outer.x + outer.width && inner.y + inner.height <= outer.y + outer.height;
  const crossed = added.canvas.nodes.find((node) => node.id !== extraNode.id && overlaps(node, extraNode) && !(node.type === "group" && within(extraNode, node)));
  check(crossed === undefined, `The added screen lies across ${crossed?.id}.`);
  await waitIdle(window);
  await window.waitUntil("the added screen on the canvas", () => hasNode(window, extraNode.id), { timeout: 10_000 });
  await fit(window);
  await window.screenshot("09-existing-added");

  // SCN-586 (empty canvas): Add a screen at the centre opens the Design a screen composer.
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await showCanvas(window, EMPTY);
      const centred = await window.waitUntil("Add a screen on the empty canvas", () =>
        window.evaluate(`(() => {
          const button = [...document.querySelectorAll(".canvas-empty button")].find((candidate) => candidate.textContent.trim() === "Add a screen");
          if (button === undefined) return null;
          const box = button.getBoundingClientRect();
          const stage = document.querySelector(${JSON.stringify(STAGE)}).getBoundingClientRect();
          return Math.abs(box.left + box.width / 2 - (stage.left + stage.width / 2)) < 4 && Math.abs(box.top + box.height / 2 - (stage.top + stage.height / 2)) < 4 ? true : null;
        })()`), { timeout: 10_000 });
      check(centred, "Add a screen is not at the canvas's centre.");
      await window.screenshot(`10-empty-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.setAppearance("Light");
  await window.emulateViewport(1400, 820);
  await window.evaluate(`[...document.querySelectorAll(".canvas-empty button")].find((candidate) => candidate.textContent.trim() === "Add a screen").click()`);
  await window.waitUntil("the Design a screen composer from the empty canvas", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)})?.querySelector(".discussion-title")?.textContent === "Design a screen"`), { timeout: 10_000 });
  await window.screenshot("11-empty-composer");
  await window.emulateViewport(null);
}
