// SPEC-024 T6.2, the canvas view (SCN-557, SCN-558, SCN-559, SCN-579 for a canvas): `app.canvas` of
// the fixture (two sections, six screens, one in the `#payment-failed` state, five steps, an unknown
// node type) opens view only from the Documents menu's Designs group; labels and arrows keep their
// size from 10 % to 100 %; the failed state shows its error sheet; screens at a readable size near
// the view run live (each one registered view, never more than 12), the others show the picture of
// their last render, and panning a screen back into view runs it live again; a step whose start
// element is missing is marked; a canvas that does not parse opens in Source with its error and
// position, and Read shows the problem with Open as source. Viewing writes nothing to the project;
// only the picture cache gains files.

import { cpSync, existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";
import { chooseMenuEntry } from "./design-steps.mjs";
import { invoke } from "./fake-provider.mjs";

export const name = "canvas-view";
export const description =
  "a canvas of six screens opens view only: sections, labels and steps at constant size, live screens near the view (at most 12) and pictures elsewhere, the failed state, a missing start element, an invalid canvas in Source; viewing writes nothing";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "canvas-view");
const CANVAS = "app.canvas";
const BROKEN = "broken.canvas";
const STAGE = ".canvas-stage";
const SCREENS = ["welcome", "sign-in", "verify", "cart", "payment", "payment-failed"];

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const gitStatus = (directory) =>
  spawnSync("git", ["status", "--porcelain", "--untracked-files=all"], { cwd: directory, encoding: "utf8" }).stdout;

/** The files of the app's picture cache. */
const cachedPictures = (app) => {
  const folder = join(app.runDirectory, "data", "cache", "design-pictures");
  return existsSync(folder) ? readdirSync(folder).filter((file) => !file.endsWith(".tmp")) : [];
};

/** Opens `path` of the fixture specification from the Documents menu, which lists it under Designs. */
export async function openCanvasDocument(window, path) {
  const switcher = 'button[aria-label="More documents"], button.file-strip-switcher';
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    if ((await selectedFileTab(window))?.includes(path)) return;
    await window.click(switcher);
    await window.waitForSelector('[role="menu"]');
    const menu = await window.evaluate(`document.querySelector('[role="menu"]').innerText`);
    const designs = menu.indexOf("Designs");
    check(designs >= 0 && menu.indexOf(path) > designs, `The Documents menu does not list ${path} under Designs: ${JSON.stringify(menu)}.`);
    await chooseMenuEntry(window, path);
    await window
      .waitUntil(`${path} to be the shown document`, async () => (await selectedFileTab(window))?.includes(path), { timeout: 5_000 })
      .catch((error) => {
        if (attempt === 3) throw error;
      });
  }
}

/** What the canvas shows: its zoom, each screen's box, whether it runs live and has a picture, and its frame's view. */
const canvasState = (window) =>
  window.evaluate(`(() => {
    const stage = document.querySelector(${JSON.stringify(STAGE)});
    if (stage === null) return null;
    const room = stage.getBoundingClientRect();
    const screens = [...stage.querySelectorAll(".canvas-screen")].map((screen) => {
      const box = screen.getBoundingClientRect();
      const frame = screen.querySelector("iframe.canvas-screen-frame");
      return {
        id: screen.dataset.nodeId,
        left: box.left - room.left, top: box.top - room.top, width: box.width, height: box.height,
        live: screen.dataset.live !== undefined,
        picture: screen.querySelector("img.canvas-screen-picture")?.complete === true,
        view: frame === null ? null : new URL(frame.src).pathname.split("/")[1],
      };
    });
    const height = (selector) => [...document.querySelectorAll(selector)].map((element) => Math.round(element.getBoundingClientRect().height));
    return {
      zoom: document.querySelector(".canvas-zoom-level")?.textContent ?? null,
      room: { width: room.width, height: room.height },
      screens,
      frames: stage.querySelectorAll("iframe").length,
      sectionTitles: height(".canvas-section-title"),
      screenLabels: height(".canvas-screen-label"),
      stepLabels: height(".canvas-step-label"),
      steps: stage.querySelectorAll(".canvas-step").length,
      outlines: stage.querySelectorAll(".canvas-step-outline").length,
      notFound: [...stage.querySelectorAll(".canvas-step-not-found")].map((element) => element.dataset.stepId),
    };
  })()`);

/** Chooses `label` (Fit, 25%, 50%, 100%, 200%) in the canvas bar's zoom menu and waits for the canvas to rest there. */
async function zoomWithMenu(window, label) {
  await window.click(".canvas-zoom-level");
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
  if (label !== "Fit") {
    await window.waitUntil(`the canvas at ${label}`, async () => (await canvasState(window))?.zoom === label);
  }
  await settle(window);
}

/** 10 %: 25 % from the menu, then Zoom out once. */
async function zoomToTenPercent(window) {
  await zoomWithMenu(window, "25%");
  await window.click('.canvas-bar button[aria-label="Zoom out"]');
  await window.waitUntil("the canvas at 10%", async () => (await canvasState(window))?.zoom === "10%");
  await settle(window);
}

/** Waits past the zoom animation and the live screens' settling time. */
const settle = (window) => window.evaluate("new Promise((resolve) => setTimeout(resolve, 600))");

/** Jumps to a section from the Sections menu. */
async function showSection(window, label) {
  await window.clickByName("Sections", { role: "button" });
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
  await settle(window);
}

/** Moves the canvas with the mouse wheel over the stage (no modifier: the wheel scrolls). */
async function wheel(window, deltaX, deltaY) {
  const centre = await window.evaluate(`(() => {
    const box = document.querySelector(${JSON.stringify(STAGE)}).getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  })()`);
  const steps = 10;
  for (let step = 0; step < steps; step += 1) {
    await window.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: centre.x, y: centre.y, deltaX: deltaX / steps, deltaY: deltaY / steps });
  }
  await settle(window);
}

/**
 * The live rule (design §20) from what the page shows: a screen runs live when it is drawn at least
 * 160 px wide within one stage size of the stage, nearest the centre first, at most 12. Checks the
 * page against it and that no more than 12 frames exist.
 */
function assertLiveRule(state, where) {
  const { width, height } = state.room;
  const near = (screen) =>
    screen.width >= 160 &&
    screen.left < width * 2 && screen.left + screen.width > -width &&
    screen.top < height * 2 && screen.top + screen.height > -height;
  const distance = (screen) => Math.hypot(screen.left + screen.width / 2 - width / 2, screen.top + screen.height / 2 - height / 2);
  const expected = state.screens.filter(near).sort((a, b) => distance(a) - distance(b)).slice(0, 12).map((screen) => screen.id).sort();
  const live = state.screens.filter((screen) => screen.live).map((screen) => screen.id).sort();
  check(state.frames <= 12, `${where}: ${String(state.frames)} live frames; at most 12 may run.`);
  check(JSON.stringify(live) === JSON.stringify(expected), `${where}: live screens ${JSON.stringify(live)}; the rule gives ${JSON.stringify(expected)}.`);
}

/** Every live frame's view answers `design_view_accounting`: one registered view each. */
async function assertViewsRegistered(window, state, where) {
  const views = state.screens.filter((screen) => screen.view !== null).map((screen) => screen.view);
  check(new Set(views).size === views.length, `${where}: two screens share a view: ${JSON.stringify(views)}.`);
  for (const view of views) await invoke(window, "design_view_accounting", { view_id: view });
  return views;
}

/** The labels, steps and section titles are as tall at every zoom (constant size, REQ-232.2). */
function assertConstantSize(states) {
  const heights = (key) => [...new Set(states.flatMap((state) => state[key]))];
  for (const key of ["sectionTitles", "screenLabels", "stepLabels"]) {
    const found = heights(key);
    check(found.length === 1, `The ${key} change size with the zoom: ${JSON.stringify(Object.fromEntries(states.map((state) => [state.zoom, state[key]])))}.`);
  }
}

async function screenshotZooms(window, appearance) {
  const states = [];
  await zoomToTenPercent(window);
  await window.screenshot(`${appearance}-10`);
  states.push(await canvasState(window));
  await zoomWithMenu(window, "50%");
  await window.waitUntil("the live screens to render", async () => (await canvasState(window)).screens.filter((screen) => screen.live).length > 0);
  await settle(window);
  await window.screenshot(`${appearance}-50`);
  states.push(await canvasState(window));
  await zoomWithMenu(window, "100%");
  await settle(window);
  await window.screenshot(`${appearance}-100`);
  states.push(await canvasState(window));
  return states;
}

export async function run(app) {
  const { window } = app;
  const specification = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  cpSync(FIXTURE, specification, { recursive: true });
  const before = gitStatus(app.projectDirectory);
  const canvasBytes = readFileSync(join(specification, CANVAS), "utf8");
  await window.emulateViewport(1280, 800);
  await addFixtureProject(app);
  await window.setAppearance("Light");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });

  // SCN-557: the canvas opens view only, fitted, with its sections, placeholder, labels and steps.
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
  await window.waitUntil("the canvas's screens", async () => (await canvasState(window))?.screens.length === SCREENS.length, { timeout: 20_000 });
  await settle(window);
  const fitted = await canvasState(window);
  check(fitted.steps === 5, `The canvas draws ${String(fitted.steps)} steps; expected 5.`);
  check(fitted.sectionTitles.length === 2, `The canvas shows ${String(fitted.sectionTitles.length)} section titles; expected 2.`);
  check(
    await window.evaluate(`document.querySelector(".canvas-stand-in[data-placeholder]") !== null && document.querySelector(".design-button, .design-bar:not(.canvas-bar)") === null`),
    "The unknown node type has no placeholder, or the canvas shows design-mode controls (it opens view only).",
  );
  check(
    await window.evaluate(`document.querySelector(".canvas-screen-label .canvas-start-badge")?.closest(".canvas-screen-label").dataset.nodeId === "welcome"`),
    "The start screen's label is not marked Start.",
  );
  assertLiveRule(fitted, "Fit");
  await window.screenshot("01-fit");

  // SCN-559 (pictures): each section fitted shows its screens at a readable size; they run live and,
  // once rendered and wholly in view, are pictured into the cache.
  await showSection(window, "Sign in");
  await window.waitUntil("the sign-in screens to be pictured", async () => cachedPictures(app).length >= 3, { timeout: 30_000 });
  const signIn = await canvasState(window);
  assertLiveRule(signIn, "Sign in section");
  const signInViews = await assertViewsRegistered(window, signIn, "Sign in section");
  check(signInViews.length >= 3, `The sign-in section runs ${String(signInViews.length)} screens live; expected its three.`);
  await window.waitUntil("the start elements to be outlined", async () => (await canvasState(window)).outlines >= 2);
  await window.waitUntil(
    "the missing start element to be marked",
    async () => (await canvasState(window)).notFound.includes("step-verified"),
  );
  await window.screenshot("02-section-sign-in");
  await showSection(window, "Checkout");
  await window.waitUntil("every screen to be pictured", async () => cachedPictures(app).length >= SCREENS.length, { timeout: 30_000 });
  const checkout = await canvasState(window);
  assertLiveRule(checkout, "Checkout section");
  await assertViewsRegistered(window, checkout, "Checkout section");
  // The failed state shows its error sheet.
  const sheet = await window.evaluateInFrame(
    '.canvas-screen[data-node-id="payment-failed"] iframe',
    `getComputedStyle(document.getElementById("error-sheet")).display`,
  );
  check(sheet === "block", `The screen in the payment-failed state shows no error sheet (display ${JSON.stringify(sheet)}).`);
  const plain = await window.evaluateInFrame(
    '.canvas-screen[data-node-id="payment"] iframe',
    `getComputedStyle(document.getElementById("error-sheet")).display`,
  );
  check(plain === "none", `The payment screen without a state shows the error sheet (display ${JSON.stringify(plain)}).`);
  await window.screenshot("03-section-checkout");

  // SCN-557: labels and arrows keep their size at 10 %, 50 % and 100 %, in light and dark. At 10 %
  // no screen runs live and every screen shows its picture; the views that ran are ended.
  const light = await screenshotZooms(window, "light");
  const tenPercent = light[0];
  check(tenPercent.frames === 0 && tenPercent.screens.every((screen) => screen.picture), `At 10 % the screens are not all pictures: ${JSON.stringify(tenPercent.screens)}.`);
  for (const view of signInViews) {
    const ended = await invoke(window, "design_view_accounting", { view_id: view }).then(() => false, () => true);
    check(ended, `The view ${view} of a screen that stopped running live is still registered.`);
  }
  for (const state of light) assertLiveRule(state, `Light ${state.zoom}`);
  assertConstantSize(light);
  await window.setAppearance("Dark");
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE);
  const dark = await screenshotZooms(window, "dark");
  assertConstantSize([...light, ...dark]);
  await window.setAppearance("Light");
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE);

  // SCN-559: at 100 %, scrolled away below the canvas no screen runs live; scrolled back, the
  // checkout screens run live again.
  await zoomWithMenu(window, "100%");
  await wheel(window, 0, 3000);
  const away = await canvasState(window);
  assertLiveRule(away, "Scrolled away");
  check(away.frames === 0, `Scrolled away from every screen, ${String(away.frames)} screens still run live.`);
  await wheel(window, 0, -1600);
  await window.waitUntil("a screen to run live again", async () => (await canvasState(window)).frames > 0);
  const back = await canvasState(window);
  assertLiveRule(back, "Scrolled back");
  await assertViewsRegistered(window, back, "Scrolled back");
  await window.screenshot("04-scrolled-back");

  // Two quick drags over a screen move the canvas; the double click they make opens no screen.
  const over = back.screens.find((screen) => screen.live);
  check(over !== undefined, "No live screen to drag over.");
  const room = await window.evaluate(`(() => { const box = document.querySelector(${JSON.stringify(STAGE)}).getBoundingClientRect(); return { left: box.left, top: box.top }; })()`);
  const from = { x: room.left + over.left + over.width / 2, y: room.top + over.top + over.height / 2 };
  for (const clickCount of [1, 2]) {
    const mouse = { button: "left", buttons: 1, clickCount };
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x, y: from.y });
    await window.send("Input.dispatchMouseEvent", { type: "mousePressed", x: from.x, y: from.y, ...mouse });
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x + 30, y: from.y + 20, ...mouse });
    await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: from.x + 30, y: from.y + 20, ...mouse });
  }
  await settle(window);
  const dragged = await canvasState(window);
  check(dragged.zoom === back.zoom, `Two quick drags changed the zoom from ${String(back.zoom)} to ${String(dragged.zoom)}.`);
  check(!(await window.evaluate(`document.querySelector(${JSON.stringify(STAGE)})?.dataset.focused !== undefined`)), "Two quick drags opened a screen.");

  // Ctrl+wheel zooms around the pointer within 6 % to 200 %.
  const stageCentre = await window.evaluate(`(() => { const box = document.querySelector(${JSON.stringify(STAGE)}).getBoundingClientRect(); return { x: box.left + box.width / 2, y: box.top + box.height / 2 }; })()`);
  for (let step = 0; step < 30; step += 1) {
    await window.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: stageCentre.x, y: stageCentre.y, deltaX: 0, deltaY: 100, modifiers: 2 });
  }
  await window.waitUntil("the canvas at its smallest zoom", async () => (await canvasState(window)).zoom === "6%");

  // SCN-558: a canvas that does not parse opens in Source with the error and its position; Read
  // shows the problem with Open as source.
  await openCanvasDocument(window, BROKEN);
  await window.waitUntil("the broken canvas's source with its problem", () =>
    window.evaluate(`/"nodes"/.test(document.querySelector(".source-view")?.shadowRoot?.textContent ?? "") && /line 6/.test(document.querySelector(".document-reader")?.innerText ?? "")`),
  { timeout: 20_000 }).catch(async (error) => {
    await window.screenshot("99-invalid-source-failed");
    const shown = await window.evaluate(`({ reader: document.querySelector(".document-reader")?.innerText.slice(0, 400), source: document.querySelector(".source-view")?.shadowRoot?.textContent.length ?? null })`);
    throw new StepFailure(`${error.message} The reader shows ${JSON.stringify(shown)}.`);
  });
  await window.screenshot("05-invalid-source");
  await window.clickByName("Read", { role: "radio" });
  await window.waitForSelector(".canvas-problem");
  const problem = await window.evaluate(`document.querySelector(".canvas-problem").innerText`);
  check(/line 6/.test(problem), `Read shows ${JSON.stringify(problem)}; expected the parse error with its position.`);
  await window.screenshot("06-invalid-read");
  await window.clickByName("Open as source", { role: "button" });
  await window.waitForSelector(".source-view");

  // SCN-579 (canvas): viewing wrote nothing to the project; only the picture cache gained files.
  check(gitStatus(app.projectDirectory) === before, "Viewing the canvas changed the project's files.");
  check(readFileSync(join(specification, CANVAS), "utf8") === canvasBytes, "Viewing the canvas changed its bytes.");
  check(cachedPictures(app).length >= SCREENS.length, `The picture cache holds ${String(cachedPictures(app).length)} pictures.`);
  await window.emulateViewport(null);
}
