// SPEC-024 T6.3, selection and requests across the screens of a canvas (SCN-549, SCN-560, SCN-565 across
// screens, SCN-490; the canvas-view fixture): the canvas bar's Select picks an element on Sign in and,
// with Shift, one on Verify; the dialog reads "2 elements on 2 screens" and the request to your agent has
// two places (with their canvas nodes) and two pictures, one per screen, and the agent context names both
// screens and the canvas. Area across Sign in and Verify opens "Area · ‹screen›, ‹screen›" and sends one
// region per screen with a picture each. A click on a screen's label with Select selects the whole screen
// ("Whole design · ‹screen›"). Double-clicking Verify's label opens it: the other screens fade, the bar
// shows "Canvas", the screen and its size, a request there is on screens/verify.html, and Esc returns.
// the menu's Link to screen… on Sign in's Continue draws a step line that follows the pointer, and a click on
// Welcome writes the step from #continue.
// Light and dark at 1400 and 900 px. First of all, the process working set with no live screen, with 12
// live screens (a 12-screen canvas at 50 %) and after they stopped, logged for evidence/t6.3-canvas-memory.md. Needs the fake-codex
// binary.

import { cpSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, PANEL_TOGGLE, panelState, selectedFileTab, setRecipient } from "./fixture-project.mjs";
import { chooseMenuEntry, DIALOG, DIALOG_FIELD, clickDialogField, dialogState, openDesignRequest, SELECTION_MENU, selectionMenuEntries, TRAY } from "./design-steps.mjs";
import { openCanvasDocument } from "./canvas-view.scenario.mjs";

export const name = "canvas-select";
export const description =
  "selection across canvas screens: Shift-click on two screens sends two places and two pictures, Area across two screens, a whole screen by its label, open-screen focus mode, light and dark at 1400 and 900 px, and the working set with 12 live screens (needs the fake-codex binary)";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "canvas-view");
const CANVAS = "app.canvas";
const GRID = "grid.canvas";
const STAGE = ".canvas-stage";
const SELECT = '.canvas-bar button[aria-label="Select"]';
const AREA = '.canvas-bar button[aria-label="Area"]';
const MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] }];

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (window, milliseconds) => window.evaluate(`new Promise((resolve) => setTimeout(resolve, ${String(milliseconds)}))`);
const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);
const pressed = (window, selector) => window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.getAttribute("aria-pressed") === "true"`);

/** The `turn/start` requests the fake received. */
const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

/** The name a screen's label shows. */
const screenName = (window, id) =>
  window.evaluate(`document.querySelector('.canvas-screen-label[data-node-id="${id}"] .canvas-screen-name')?.textContent ?? null`);

/** The window point at the centre of the first element matching `selector`. */
const centreOf = (window, selector) =>
  window.evaluate(`(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (element === null) return null;
    const box = element.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  })()`);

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

/**
 * Clicks `selector` in screen `id` until `done`. The probe takes Select a moment after the frame is
 * marked as picking, and a click before that, or one the frame drops while it takes focus, does
 * nothing; so each try first hovers until the screen shows a hover mark (hovering changes nothing).
 * A plain click is repeated while nothing changed, since picking the same element again is
 * harmless; a Shift-click is not idempotent (a second one on a kept element unkeeps it), so it is
 * sent once and given longer.
 */
async function pickOnScreen(window, id, selector, description, done, { shift = false } = {}) {
  await window.waitUntil(`${id} to hold Select`, () => window.evaluate(`document.querySelector('.canvas-screen[data-node-id="${id}"][data-picking] iframe') !== null`), { timeout: 15_000 });
  const state = () => window.evaluate(`document.querySelector(".design-selection-dialog .comment-composer-quote")?.textContent ?? null`);
  const hovered = () => window.evaluate(`document.querySelector('.canvas-places-screen[data-node-id="${id}"] .design-mark[data-kind="hover"]') !== null`);
  // A move to the same point fires no new mousemove, so each hover moves by a pixel.
  let nudge = 0;
  const click = async () => {
    let point = null;
    await window.waitUntil(`the hover mark on ${selector} of ${id}`, async () => {
      point = await framePoint(window, id, selector);
      nudge = 1 - nudge;
      await window.hoverAt(point.x + nudge, point.y);
      return hovered();
    }, { timeout: 15_000 });
    await window.clickAt(point.x + nudge, point.y, { shift });
  };
  try {
    if (shift) {
      await click();
      await window.waitUntil(description, done, { timeout: 10_000 });
    } else {
      await window.waitUntil(description, async () => {
        const before = await state();
        await click();
        await window.waitUntil("the click to reach the canvas", async () => (await done()) || (await state()) !== before, { timeout: 3_000 }).catch(() => undefined);
        return done();
      }, { timeout: 20_000 });
    }
  } catch (error) {
    await window.screenshot(`failed-${id}`);
    throw new StepFailure(`${error.message} The quote line reads ${JSON.stringify(await state())}.`);
  }
}

/** Drags with the real mouse from window point `from` to `to`. */
async function drag(window, from, to) {
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...from });
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  for (const step of [0.2, 0.5, 0.8, 1]) {
    const point = { x: from.x + (to.x - from.x) * step, y: from.y + (to.y - from.y) * step };
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...point, button: "left", buttons: 1 });
  }
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
}

const focusStage = (window) => window.evaluate(`document.querySelector(${JSON.stringify(STAGE)}).focus()`);

/** Hides the Discussions panel a sent request opened over the canvas. */
async function hidePanel(window) {
  await window.waitUntil("the request's thread to open", async () => (await panelState(window)) !== "hidden", { timeout: 10_000 });
  await window.click(PANEL_TOGGLE);
  await window.waitUntil("the panel to hide", async () => (await panelState(window)) === "hidden");
}

/** Double-clicks screen `id`'s label with no tool on, which opens the screen, and waits for its bar. */
async function openScreen(window, id) {
  for (const tool of [SELECT, AREA]) {
    if (await pressed(window, tool)) await window.click(tool);
  }
  // The canvas is read again after a write (Link to screen…): the label is drawn once the new canvas shows.
  const label = await window
    .waitUntil(`${id}'s label`, () => centreOf(window, `.canvas-screen-label[data-node-id="${id}"]`), { timeout: 10_000 })
    .catch(async (error) => {
      await window.screenshot(`failed-label-${id}`);
      const state = await window.evaluate(`({
        labels: [...document.querySelectorAll(".canvas-screen-label")].map((label) => label.dataset.nodeId),
        loading: document.querySelector(".canvas-stage .loading-status") !== null,
        world: document.querySelector(".canvas-world")?.style.transform ?? null,
      })`);
      throw new StepFailure(`${error.message} ${JSON.stringify(state)}`);
    });
  for (const clickCount of [1, 2]) {
    await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...label, button: "left", buttons: 1, clickCount });
    await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...label, button: "left", buttons: 0, clickCount });
  }
  await window.waitForSelector(".canvas-focus-bar", { timeout: 5_000 });
  await pause(window, 600);
}

/** Opens `canvas` at `width` and shows its Sign in section, where Welcome, Sign in and Verify run live. */
async function showSignIn(window, canvas, width) {
  await window.emulateViewport(width, 800);
  await openCanvasDocument(window, canvas);
  await window.waitForSelector(STAGE, { timeout: 20_000 });
  await window.waitUntil("the canvas's screens", () => window.evaluate(`document.querySelectorAll(".canvas-screen").length >= 6`), { timeout: 20_000 });
  await window.clickByName("Sections", { role: "button" });
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Sign in");
  await window.waitUntil("Sign in and Verify to run live", () =>
    window.evaluate(`["sign-in", "verify"].every((id) => document.querySelector('.canvas-screen[data-node-id="' + id + '"][data-live] iframe') !== null)`), { timeout: 20_000 });
  await pause(window, 600);
}

/** Turns the canvas bar's `tool` on. */
async function chooseTool(window, selector) {
  if (!(await pressed(window, selector))) await window.click(selector);
  await window.waitUntil(`${selector} to be on`, () => pressed(window, selector));
}

/** The message and the places of the newest design request discussion of the specification. */
async function newestRequest(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  const conversationId = page.items[0].id;
  const message = (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages[0];
  const shown = await invoke(window, "design_request_places", { conversation_id: conversationId });
  return { message, places: shown?.places ?? [] };
}

/** The working set of the app's process and every process it started, in bytes, and how many there are. */
function workingSet(pid) {
  const script = `$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, WorkingSetSize
$ids = New-Object 'System.Collections.Generic.HashSet[int]'
[void]$ids.Add(${String(pid)})
do { $added = $false; foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId) -and $ids.Add([int]$p.ProcessId)) { $added = $true } } } while ($added)
$tree = $all | Where-Object { $ids.Contains([int]$_.ProcessId) }
"$(($tree | Measure-Object WorkingSetSize -Sum).Sum) $(@($tree).Count)"`;
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8" });
  const [bytes, count] = result.stdout.trim().split(" ").map(Number);
  return { bytes, count };
}

const megabytes = (bytes) => `${(bytes / (1024 * 1024)).toFixed(0)} MiB`;

/** A 12-screen canvas of the fixture's designs in three rows of four. */
function gridCanvas() {
  const files = ["welcome", "sign-in", "verify", "cart", "payment", "payment"];
  const nodes = Array.from({ length: 12 }, (_, index) => ({
    file: `screens/${files[index % files.length]}.html`,
    height: 852,
    id: `grid-${String(index + 1)}`,
    type: "file",
    width: 393,
    x: (index % 4) * 433,
    y: Math.floor(index / 4) * 892,
  }));
  return `${JSON.stringify({ edges: [], nodes }, null, 2)}\n`;
}

/** Screenshots of the canvas with an element picked on Sign in and its dialog, as `appearance` at `width`. */
async function screenshotSelecting(window, appearance, width) {
  await showSignIn(window, CANVAS, width);
  if (width < 1000) {
    // The fitted section draws its screens too small to run live here; 50 % runs Sign in live.
    await window.click(".canvas-zoom-level");
    await window.waitForSelector('[role="menu"]');
    await chooseMenuEntry(window, "50%");
    await window.waitUntil("Sign in to run live at 50 %", () =>
      window.evaluate(`document.querySelector('.canvas-screen[data-node-id="sign-in"][data-live] iframe') !== null`), { timeout: 20_000 });
    await pause(window, 600);
  }
  await chooseTool(window, SELECT);
  await pickOnScreen(window, "sign-in", "#continue", "the dialog on Continue", () => dialogOpen(window));
  await window.screenshot(`${appearance}-${String(width)}-dialog`);
  const clipped = await window.truncatedTexts(".canvas-bar button");
  check(clipped.length === 0, `The canvas bar cuts off ${JSON.stringify(clipped)} at ${String(width)} px.`);
  const inside = await window.evaluate(`(() => {
    const dialog = document.querySelector(${JSON.stringify(DIALOG)}).getBoundingClientRect();
    return dialog.left >= 0 && dialog.top >= 0 && dialog.right <= window.innerWidth + 1 && dialog.bottom <= window.innerHeight + 1;
  })()`);
  check(inside, `The dialog leaves the window at ${String(width)} px.`);
  await window.press("Escape");
  await window.waitUntil("the dialog to close", async () => !(await dialogOpen(window)));
  // An open screen at this size.
  await openScreen(window, "verify");
  await window.screenshot(`${appearance}-${String(width)}-open-screen`);
  const focusClipped = await window.truncatedTexts(".canvas-focus-bar button");
  check(focusClipped.length === 0, `The open screen's bar cuts off ${JSON.stringify(focusClipped)} at ${String(width)} px.`);
  await focusStage(window);
  await window.press("Escape");
  await window.waitUntil("the canvas to come back", () => window.evaluate(`document.querySelector(".canvas-focus-bar") === null`));
}

export async function run(app) {
  const { window } = app;
  const specificationDirectory = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  cpSync(FIXTURE, specificationDirectory, { recursive: true });
  writeFileSync(join(specificationDirectory, GRID), gridCanvas());
  await window.emulateViewport(1400, 800);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests, models: MODELS, localImages: true });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  await window.setAppearance("Light");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const spec = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(FIXTURE_SPECIFICATION));
  check(spec !== undefined, "The fixture specification is not in the catalog.");
  await measureTwelveLive(app);

  await showSignIn(window, CANVAS, 1400);
  const signIn = await screenName(window, "sign-in");
  const verify = await screenName(window, "verify");
  const welcome = await screenName(window, "welcome");
  check(signIn !== null && verify !== null && welcome !== null, "The screens show no names.");

  // The canvas opens view only; Select (V) makes the live screens hold the frame's Select.
  check(!(await pressed(window, SELECT)) && !(await pressed(window, AREA)), "A tool is on when the canvas opens.");
  await focusStage(window);
  await window.press("v");
  await window.waitUntil("V to choose Select", () => pressed(window, SELECT));

  // SCN-549: a heading on Sign in, then with Shift the heading on Verify.
  await pickOnScreen(window, "sign-in", "#title", "the dialog on Sign in's heading", () => dialogOpen(window));
  let dialog = await dialogState(window);
  check(dialog.quote.includes(signIn), `The quote line reads ${JSON.stringify(dialog.quote)}; expected it to name ${signIn}.`);
  await pickOnScreen(window, "verify", "#title", "Verify's heading to join the request", async () => (await dialogState(window))?.quote === "2 elements on 2 screens", { shift: true });
  check(await window.evaluate(`document.querySelector(${JSON.stringify(TRAY)}) !== null`), "The kept place on Sign in is not in the tray.");
  const drawnMarks = () =>
    window.evaluate(`[...document.querySelectorAll(".canvas-places-screen .design-mark")].map((mark) => mark.closest(".canvas-places-screen").dataset.nodeId + ":" + mark.dataset.kind)`);
  await window.waitUntil("the two places drawn on their screens", async () => {
    const marks = await drawnMarks();
    return marks.includes("sign-in:kept") && marks.includes("verify:selection");
  }, { timeout: 5_000 }).catch(async (error) => {
    await window.screenshot("failed-marks");
    throw new StepFailure(`${error.message} Drawn: ${JSON.stringify(await drawnMarks())}.`);
  });
  await window.screenshot("01-two-screens");
  await openDesignRequest(window);
  await setRecipient(window, DIALOG, "own_agent");
  await clickDialogField(window);
  await window.type("Make these headings match");
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes("match")`));
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)), { timeout: 30_000 });
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 60_000 });
  let sent = await newestRequest(window, spec.id);
  const nodes = sent.places.map((place) => place.screen_node);
  check(sent.places.length === 2 && nodes.includes("sign-in") && nodes.includes("verify"), `The request's places are ${JSON.stringify(sent.places.map((place) => [place.screen_path, place.screen_node]))}.`);
  const pictured = sent.message.design_pictures.map((picture) => [picture.screen_path, "Attached" in picture.content]);
  check(
    pictured.length === 2 && pictured.every(([, attached]) => attached) && new Set(pictured.map(([screen]) => screen)).size === 2,
    `The message's pictures are ${JSON.stringify(sent.message.design_pictures)}; expected one attached picture per screen.`,
  );
  const turn = JSON.stringify(turnStarts(requests)[0]);
  check(turn.includes("screens/sign-in.html") && turn.includes("screens/verify.html"), "The agent context does not name both screens.");
  check(turn.includes(CANVAS), "The agent context does not name the canvas.");
  await pause(window, 1_000);
  await window.screenshot("02-sent");
  await hidePanel(window);

  // SCN-565 across screens: an area from Sign in's right part to Verify's left part.
  await focusStage(window);
  await window.press("r");
  await window.waitUntil("R to choose Area", () => pressed(window, AREA));
  const from = await window.evaluate(`(() => { const box = document.querySelector('.canvas-screen[data-node-id="sign-in"]').getBoundingClientRect(); return { x: box.right - box.width * 0.3, y: box.top + box.height * 0.1 }; })()`);
  const to = await window.evaluate(`(() => { const box = document.querySelector('.canvas-screen[data-node-id="verify"]').getBoundingClientRect(); return { x: box.left + box.width * 0.3, y: box.top + box.height * 0.25 }; })()`);
  await drag(window, from, to);
  await window.waitUntil("the dialog on the area", () => dialogOpen(window), { timeout: 5_000 }).catch(async (error) => {
    await window.screenshot("failed-area");
    throw error;
  });
  dialog = await dialogState(window);
  check(dialog.quote === `Area · ${signIn}, ${verify}`, `The area's quote line reads ${JSON.stringify(dialog.quote)}.`);
  check(
    await window.evaluate(`document.querySelectorAll('.canvas-places .design-mark[data-kind="selection"][data-area]').length === 2`),
    "The area is not drawn on both screens.",
  );
  await window.screenshot("03-area-across-screens");
  await openDesignRequest(window);
  await clickDialogField(window);
  await window.type("Line these up");
  await window.press("Enter");
  await window.waitUntil("the area request to post", async () => !(await dialogOpen(window)), { timeout: 30_000 });
  await window.waitUntil("the second turn", () => turnStarts(requests).length === 2, { timeout: 60_000 });
  sent = await newestRequest(window, spec.id);
  check(
    sent.places.length === 2 && sent.places.every((place) => typeof place.target === "object" && "Area" in place.target),
    `The area request's places are ${JSON.stringify(sent.places.map((place) => place.target))}.`,
  );
  check(sent.message.design_pictures.filter((picture) => "Attached" in picture.content).length === 2, `The area request's pictures are ${JSON.stringify(sent.message.design_pictures)}.`);
  await hidePanel(window);

  // SCN-490: with Select, a click on Welcome's label selects the whole screen.
  await focusStage(window);
  await window.press("v");
  await window.waitUntil("V to choose Select", () => pressed(window, SELECT));
  const welcomeLabel = await centreOf(window, '.canvas-screen-label[data-node-id="welcome"]');
  await window.clickAt(welcomeLabel.x, welcomeLabel.y);
  await window.waitUntil("the dialog on the whole screen", async () => (await dialogState(window))?.quote === `Whole design·${welcome}`, { timeout: 5_000 }).catch(async (error) => {
    throw new StepFailure(`${error.message} The quote line reads ${JSON.stringify((await dialogState(window))?.quote)}.`);
  });
  await window.screenshot("04-whole-screen");
  await window.press("Escape");
  await window.waitUntil("the dialog to close", async () => !(await dialogOpen(window)));

  // Link to screen… (REQ-234.1): the menu's Link to screen… on Sign in's Continue button draws a step line from
  // it that follows the pointer; a click on Welcome writes a step from #continue.
  const canvasFile = join(specificationDirectory, CANVAS);
  const beforeLink = readFileSync(canvasFile, "utf8");
  await pickOnScreen(window, "sign-in", "#continue", "the dialog on Sign in's Continue", () => dialogOpen(window));
  await openDesignRequest(window);
  const linkEntry = await window.waitUntil("Link to screen… in the menu", async () => (await selectionMenuEntries(window)).find((entry) => entry.label === "Link to screen…") ?? null, { timeout: 10_000 });
  check(!linkEntry.disabled, `Link to screen… is off on a canvas: ${JSON.stringify(linkEntry.title)}.`);
  await window.click(SELECTION_MENU);
  await window.waitForSelector('[role="menu"]');
  await window.screenshot("04a-link-menu");
  await chooseMenuEntry(window, "Link to screen…");
  await window.waitUntil("the step line", () => window.evaluate(`document.querySelector(".canvas-arrange-drag line") !== null && document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 5_000 });
  const welcomeBox = await centreOf(window, '.canvas-screen[data-node-id="welcome"]');
  for (const step of [0.5, 1]) {
    await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: welcomeBox.x * step + 600 * (1 - step), y: welcomeBox.y });
  }
  await window.waitUntil("Welcome to be the link's target", () => window.evaluate(`document.querySelector(".canvas-arrange-target") !== null`), { timeout: 5_000 }).catch(async (error) => {
    await window.screenshot("failed-link-target");
    const state = await window.evaluate(`(() => {
      const line = document.querySelector(".canvas-arrange-drag line");
      const under = document.elementFromPoint(${String(welcomeBox.x)}, ${String(welcomeBox.y)});
      return {
        line: line === null ? null : [line.x1.baseVal.value, line.y1.baseVal.value, line.x2.baseVal.value, line.y2.baseVal.value],
        under: under === null ? null : under.tagName + "." + under.className,
        picking: [...document.querySelectorAll(".canvas-screen[data-picking]")].map((screen) => screen.dataset.nodeId),
      };
    })()`);
    throw new StepFailure(`${error.message} ${JSON.stringify(state)} pointer ${JSON.stringify(welcomeBox)}`);
  });
  const lineEnd = await window.evaluate(`(() => {
    const line = document.querySelector(".canvas-arrange-drag line");
    const svg = line.ownerSVGElement.getBoundingClientRect();
    return { x: svg.left + line.x2.baseVal.value, y: svg.top + line.y2.baseVal.value };
  })()`);
  check(Math.abs(lineEnd.x - welcomeBox.x) < 4 && Math.abs(lineEnd.y - welcomeBox.y) < 4, `The step line ends at ${JSON.stringify(lineEnd)}, not at the pointer ${JSON.stringify(welcomeBox)}.`);
  await window.screenshot("04b-link-to-screen");
  await window.clickAt(welcomeBox.x, welcomeBox.y);
  await window.waitUntil("the link to be written", () => readFileSync(canvasFile, "utf8") !== beforeLink, { timeout: 15_000 });
  const linked = JSON.parse(readFileSync(canvasFile, "utf8")).edges.find((edge) => !JSON.parse(beforeLink).edges.some((old) => old.id === edge.id));
  check(
    linked !== undefined && linked.fromNode === "sign-in" && linked.toNode === "welcome" && linked.peerspec?.from === "#continue",
    `The linked step is ${JSON.stringify(linked)}; expected sign-in → welcome from #continue.`,
  );
  await window.waitUntil("the linked step to be drawn", () => window.evaluate(`document.querySelector('.canvas-step[data-step-id="${linked.id}"]') !== null && document.querySelector(".canvas-arrange-drag") === null`), { timeout: 10_000 });
  await window.screenshot("04c-linked");

  // SCN-560: double-clicking Verify's label opens it; a request there is on screens/verify.html; Esc returns.
  await openScreen(window, "verify");
  const bar = await window.evaluate(`document.querySelector(".canvas-focus-bar").innerText`);
  check(bar.includes("Canvas") && bar.includes(verify) && bar.includes("screens/verify.html") && /\d+ × \d+/.test(bar), `The open screen's bar reads ${JSON.stringify(bar)}.`);
  check(
    await window.evaluate(`getComputedStyle(document.querySelector('.canvas-screen[data-node-id="sign-in"]')).opacity < 0.5 && getComputedStyle(document.querySelector('.canvas-screen[data-node-id="verify"]')).opacity === "1"`),
    "The other screens do not fade.",
  );
  await window.screenshot("05-open-screen");
  await chooseTool(window, SELECT);
  await pickOnScreen(window, "verify", "#title", "the dialog on the open screen", () => dialogOpen(window));
  dialog = await dialogState(window);
  check(dialog.quote.endsWith(verify), `The open screen's quote line reads ${JSON.stringify(dialog.quote)}.`);
  await window.screenshot("06-open-screen-dialog");
  await window.press("Escape");
  await window.waitUntil("the dialog to close", async () => !(await dialogOpen(window)));
  await focusStage(window);
  await window.press("Escape");
  await window.waitUntil("Esc to return to the canvas", () => window.evaluate(`document.querySelector(".canvas-focus-bar") === null && document.querySelector(".canvas-stage[data-focused]") === null`));

  // Light and dark at 1400 and 900 px.
  await screenshotSelecting(window, "light", 1400);
  await screenshotSelecting(window, "light", 900);
  await window.setAppearance("Dark");
  await screenshotSelecting(window, "dark", 1400);
  await screenshotSelecting(window, "dark", 900);
  await window.setAppearance("Light");
  await window.emulateViewport(null);
}

/** Chooses `label` in the canvas bar's zoom menu. */
async function zoomTo(window, label) {
  await window.click(".canvas-zoom-level");
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
}

/**
 * The working set with 12 live screens, measured first, before any other canvas ran live: the
 * 12-screen canvas fitted (too small to run live), at 50 % (all 12 live), and fitted again.
 */
async function measureTwelveLive(app) {
  const { window } = app;
  await openCanvasDocument(window, GRID);
  await window.waitUntil("the grid's screens", () => window.evaluate(`document.querySelectorAll(".canvas-screen").length === 12`), { timeout: 20_000 });
  await zoomTo(window, "Fit");
  await window.waitUntil("no screen to run live", () => window.evaluate(`document.querySelectorAll(".canvas-screen[data-live]").length === 0`), { timeout: 20_000 });
  await pause(window, 5_000);
  const before = workingSet(app.process.pid);
  await zoomTo(window, "50%");
  await window.waitUntil("12 screens to run live", () =>
    window.evaluate(`document.querySelectorAll(".canvas-screen[data-live] iframe.canvas-screen-frame").length === 12`), { timeout: 30_000 });
  await pause(window, 5_000);
  const live = workingSet(app.process.pid);
  await window.screenshot("00-twelve-live");
  await zoomTo(window, "Fit");
  await window.waitUntil("the live screens to stop", () => window.evaluate(`document.querySelectorAll(".canvas-screen[data-live]").length === 0`), { timeout: 20_000 });
  await pause(window, 5_000);
  const after = workingSet(app.process.pid);
  console.log(`    working set: ${megabytes(before.bytes)} in ${String(before.count)} processes with no live screen; ${megabytes(live.bytes)} in ${String(live.count)} processes with 12 live screens (${megabytes(live.bytes - before.bytes)} more); ${megabytes(after.bytes)} in ${String(after.count)} processes after they stopped`);
}
