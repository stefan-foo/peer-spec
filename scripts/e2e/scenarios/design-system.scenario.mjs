// SPEC-024 T7.2 (SCN-564 first part, SCN-576's Edit part; REQ-235.1–.3, REQ-180.5, D52, D56, D67): a
// specification with designs is chosen as the project's design system from its ⋯ menu (a specification
// without designs offers no such entry). A canvas whose screens link its tokens.css and components.js shows
// the Components section after its own nodes: a live frame per component at its gallery state, labelled
// "used on ‹n› screens", and a Tokens frame. Tweaks on the canvas writes tokens.css as an own change of the
// design system and the canvas's screens show the new value. Component ▸ Edit on a screen's ps-button (and
// Edit from the component's frame) opens the design system's gallery in design mode with the component
// selected, and Send starts a request on the design system's specification carrying ComponentEdit and the
// component. Stop using as design system removes the section. Light and dark at 1400 and 900 px. SCN-576's
// "Send these separately" part is design-send-separately.

import { cpSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab, setRecipient } from "./fixture-project.mjs";
import { DESIGN_FRAME, DIALOG, DIALOG_FIELD, SELECTION_MENU, chooseMenuEntry, dialogState, enterDesignMode, openDesign, pickElement } from "./design-steps.mjs";
import { openCanvasDocument } from "./canvas-view.scenario.mjs";

export const name = "design-system";
export const description =
  "Use as design system from the specification menu; a canvas linking its files shows the Components section and Tokens; canvas Tweaks writes tokens.css and the screens follow; Component ▸ Edit opens the gallery and sends a request on the design system; Stop using removes the section";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "design-system");
const SYSTEM = "E2E-002-design-system";
const PLAIN = "E2E-003-plain";
const CANVAS = "app.canvas";
const HOME = "screens/home.html";
const MENU = '[role="menu"]';
const STAGE = ".canvas-stage";
const BUTTON_FRAME = '.canvas-screen[data-node-id="peerspec-components-ps-button"]';
const HOME_FRAME = '.canvas-screen[data-node-id="home"] iframe';
const FIT = '.canvas-bar button[title="Fit (Shift+1)"]';

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const pause = (window, milliseconds) => window.evaluate(`new Promise((resolve) => setTimeout(resolve, ${String(milliseconds)}))`);

const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

/** The labels of the open menu's entries, in order. */
const menuLabels = (window) =>
  window.evaluate(`[...document.querySelectorAll('${MENU} .ps-menu-label')].map((item) => item.textContent.trim())`);

/** Selects the specification row `folder` and returns the labels of its ⋯ menu, which stays open. */
async function specificationMenu(window, folder, title) {
  await window.clickByName(folder, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  // The menu's design entries depend on the selected specification's listed documents.
  await pause(window, 400);
  await window.click(`[role=treeitem] button[aria-label^="Actions for ${title}"]`);
  await window.waitForSelector(MENU);
  return menuLabels(window);
}

async function closeMenu(window) {
  await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector('${MENU}') === null`));
}

/** What the canvas shows of the design system. */
const componentsState = (window) =>
  window.evaluate(`(() => {
    const stage = document.querySelector(${JSON.stringify(STAGE)});
    if (stage === null) return null;
    const label = (id) => document.querySelector('.canvas-screen-label[data-node-id="' + id + '"]')?.textContent ?? null;
    return {
      titles: [...document.querySelectorAll(".canvas-section-title")].map((title) => title.textContent),
      frames: [...stage.querySelectorAll('.canvas-screen[data-node-id^="peerspec-components-"]')].map((screen) => screen.dataset.nodeId),
      galleryFrame: stage.querySelector(${JSON.stringify(`${BUTTON_FRAME} iframe`)})?.getAttribute("src") ?? null,
      tokens: [...stage.querySelectorAll(".canvas-tokens .canvas-token-name")].map((name) => name.textContent),
      buttonLabel: label("peerspec-components-ps-button"),
      cardLabel: label("peerspec-components-ps-card"),
      tweaks: document.querySelector('.canvas-bar button[aria-label="Tweaks"]') !== null,
    };
  })()`);

/** Jumps the canvas to its Components section from the Sections menu. */
async function showSection(window, title) {
  await window.clickByName("Sections", { role: "button" });
  await window.waitForSelector(MENU);
  await chooseMenuEntry(window, title);
  await pause(window, 800);
}

const showComponents = (window) => showSection(window, "Components");

async function screenshotCanvas(window, appearance, width) {
  await window.emulateViewport(width, 800);
  await window.setAppearance(appearance);
  await window.click(FIT);
  await pause(window, 900);
  await window.screenshot(`${appearance.toLowerCase()}-${String(width)}-canvas`);
  await showComponents(window);
  // At 900 px the section's frames are drawn below the readable width: they show their pictures.
  if (width >= 1400) {
    await window.waitUntil("the component frame to run live", async () => (await componentsState(window)).galleryFrame !== null, { timeout: 15_000 });
  }
  await pause(window, 600);
  await window.screenshot(`${appearance.toLowerCase()}-${String(width)}-components`);
  const clipped = await window.truncatedTexts(".canvas-bar button");
  check(clipped.length === 0, `The canvas bar cuts off ${JSON.stringify(clipped)} at ${String(width)} px.`);
}

/** The `--radius` the home screen's live frame computes. */
const homeRadius = (window) =>
  window
    .evaluateInFrame(HOME_FRAME, `getComputedStyle(document.documentElement).getPropertyValue("--radius").trim()`)
    .catch(() => null);

export async function run(app) {
  const { window } = app;
  const specs = join(app.projectDirectory, ".specs");
  cpSync(join(FIXTURE, "system"), join(specs, SYSTEM), { recursive: true });
  cpSync(join(FIXTURE, "plain"), join(specs, PLAIN), { recursive: true });
  cpSync(join(FIXTURE, "app"), join(specs, FIXTURE_SPECIFICATION), { recursive: true });
  await window.emulateViewport(1400, 800);
  await addFixtureProject(app);
  await window.setAppearance("Light");
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const system = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(SYSTEM));
  check(system !== undefined, "The design-system specification is not in the catalog.");

  // D67: a specification without designs offers no design-system entry.
  let labels = await specificationMenu(window, PLAIN, "E2E-003");
  check(!labels.some((label) => /design system/i.test(label)), `A specification without designs offers ${JSON.stringify(labels)}.`);
  await closeMenu(window);

  // D56: Use as design system on the specification with the gallery; then it offers Stop using.
  labels = await specificationMenu(window, SYSTEM, "E2E-002");
  check(labels.includes("Use as design system"), `The design-system specification's menu reads ${JSON.stringify(labels)}.`);
  await window.screenshot("01-use-as-design-system");
  await chooseMenuEntry(window, "Use as design system");
  await window.waitUntil("the project to name its design system", async () => {
    const projects = (await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" })).projects;
    return projects.some((project) => project.design_system === system.id);
  }, { timeout: 10_000 });
  labels = await specificationMenu(window, SYSTEM, "E2E-002");
  check(labels.includes("Stop using as design system") && !labels.includes("Use as design system"), `The design system's menu reads ${JSON.stringify(labels)}.`);
  await closeMenu(window);

  // REQ-235.2: the canvas shows the Components section with a frame per component and the Tokens frame.
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
  await window.waitUntil("the Components section", async () => (await componentsState(window))?.frames.length === 2, { timeout: 20_000 });
  let state = await componentsState(window);
  check(state.titles.includes("Components"), `The section titles read ${JSON.stringify(state.titles)}.`);
  check(JSON.stringify(state.tokens) === JSON.stringify(["--brand", "--surface", "--text", "--radius", "--space"]), `The Tokens frame lists ${JSON.stringify(state.tokens)}.`);
  check(state.tweaks, "The canvas bar has no Tweaks.");
  await showComponents(window);
  await window.waitUntil("the button's frame to run live at its gallery state", async () => (await componentsState(window)).galleryFrame?.endsWith("#ps-button") ?? false, { timeout: 15_000 });
  state = await componentsState(window);
  check(state.buttonLabel?.includes("used on 2 screens") ?? false, `The button's frame is labelled ${JSON.stringify(state.buttonLabel)}.`);
  check(state.cardLabel?.includes("used on 1 screen") ?? false, `The card's frame is labelled ${JSON.stringify(state.cardLabel)}.`);

  for (const appearance of ["Light", "Dark"]) {
    for (const width of [1400, 900]) await screenshotCanvas(window, appearance, width);
  }
  await window.emulateViewport(1400, 800);
  await window.setAppearance("Light");

  // REQ-180.5: Tweaks on the canvas writes tokens.css as an own change and the screens show the new value.
  // Fit draws the screens below the readable width; the App section shows them live.
  await showSection(window, "App");
  await window.waitUntil("the home screen to run live", async () => (await homeRadius(window)) === "6px", { timeout: 15_000 });
  await window.click('.canvas-bar button[aria-label="Tweaks"]');
  await window.waitForSelector('.design-popover[aria-label="Tweaks"]');
  await window.screenshot("02-tweaks");
  await window.click('input[aria-label="--radius value"]');
  await window.press("a", { ctrl: true });
  await window.type("14px");
  await window.press("Enter");
  await window.waitUntil("tokens.css to hold the new radius", () => readFileSync(join(specs, SYSTEM, "tokens.css"), "utf8").includes("--radius: 14px;"), { timeout: 10_000 });
  await window.press("Escape").catch(() => undefined);
  await window.waitUntil("the home screen to show the new radius", async () => (await homeRadius(window)) === "14px", { timeout: 20_000 });
  const written = readFileSync(join(specs, SYSTEM, "tokens.css"), "utf8");
  check(written.replace("--radius: 14px;", "--radius: 6px;") === readFileSync(join(FIXTURE, "system", "tokens.css"), "utf8"), "Tweaks changed more of tokens.css than the radius.");
  await window.screenshot("03-tweaked");

  // REQ-235.3: Edit from a component's frame opens the gallery with the component selected.
  await showComponents(window);
  const frameCentre = await window.evaluate(`(() => {
    const box = document.querySelector(${JSON.stringify(BUTTON_FRAME)}).getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  })()`);
  await window.rightClickAt(frameCentre.x, frameCentre.y);
  await window.waitForSelector(MENU);
  await chooseMenuEntry(window, "Edit ps-button…");
  await window.waitUntil("the gallery's dialog on the button", async () => {
    const dialog = await dialogState(window);
    return (await selectedFileTab(window))?.includes("gallery.html") && dialog !== null;
  }, { timeout: 20_000 });
  const placeholder = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)})?.placeholder ?? null`);
  check(placeholder === "What should change in ps-button?", `The gallery's dialog reads ${JSON.stringify(placeholder)}.`);
  await window.screenshot("04-edit-from-frame");
  await window.press("Escape");

  // SCN-564: Component ▸ Edit on a screen's button opens the gallery's button, and Send is a request on the design system.
  await openDesign(window, HOME);
  await enterDesignMode(window);
  await pickElement(window, "#go", "the dialog on the button", async () => (await dialogState(window)) !== null, { request: true });
  await window.click(SELECTION_MENU);
  await window.waitForSelector(MENU);
  await chooseMenuEntry(window, "Component");
  await window.waitUntil("the Component submenu", () => window.evaluate(`document.querySelectorAll('${MENU}').length === 2`));
  labels = await window.evaluate(`[...[...document.querySelectorAll('${MENU}')].at(-1).querySelectorAll(".ps-menu-label")].map((item) => item.textContent.trim())`);
  check(JSON.stringify(labels) === JSON.stringify(["Edit ps-button", "Use ps-button here", "Use ps-card here"]), `Component offers ${JSON.stringify(labels)}.`);
  await window.screenshot("05-component-menu");
  await chooseMenuEntry(window, "Edit ps-button");
  await window.waitUntil("the gallery's dialog after Edit", async () => {
    const shown = (await selectedFileTab(window))?.includes("gallery.html") ?? false;
    const field = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)})?.placeholder ?? null`);
    return shown && field === "What should change in ps-button?";
  }, { timeout: 20_000 });
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}) !== null`), "The gallery is not shown as a design.");
  await window.click(DIALOG_FIELD);
  await window.type("Rounder corners");
  await setRecipient(window, DIALOG, "own_agent");
  await window.press("Enter");
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 30_000 });
  const turn = JSON.stringify(turnStarts(requests)[0]);
  check(turn.includes('\\"action\\":\\"ComponentEdit\\"') || turn.includes('"action":"ComponentEdit"'), "The turn does not carry the ComponentEdit request.");
  check(turn.includes("ps-button"), "The turn does not name the component.");
  const discussions = await invoke(window, "discussion_anchors", { specification_id: system.id });
  check(discussions.length === 1, `The design system holds ${String(discussions.length)} discussions; expected the request.`);
  await window.screenshot("06-edit-sent");

  // D56: Stop using as design system removes the section from the canvas.
  await specificationMenu(window, SYSTEM, "E2E-002");
  await chooseMenuEntry(window, "Stop using as design system");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
  await window.waitUntil("the Components section to go", async () => {
    const shown = await componentsState(window);
    return shown !== null && shown.frames.length === 0 && !shown.titles.includes("Components") && !shown.tweaks;
  }, { timeout: 20_000 });
  await window.screenshot("07-stopped");
}
