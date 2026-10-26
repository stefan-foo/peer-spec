// SPEC-024 T6.4, Play (SCN-561 on the canvas-view fixture): Play starts on the canvas's start
// screen (Welcome) with the screens of its section named above it; clicking the start element of a
// step (Get started) shows the step's target (Sign in); clicking elsewhere briefly outlines the
// elements that start a step; Back returns; a step whose start element is not found and a step
// without one are buttons under the screen; Play from here (a screen's context menu) starts at that
// screen and Restart returns to it; Esc (from inside the screen) and Close leave Play with the focus
// back where it was. While Play shows, no screen of the canvas runs live (one live view in all).
// Light and dark at 1400 and 900 px. Play writes nothing to the project.

import { cpSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";
import { chooseMenuEntry } from "./design-steps.mjs";
import { openCanvasDocument } from "./canvas-view.scenario.mjs";

export const name = "canvas-play";
export const description =
  "Play a canvas: start screen, a click on a step's start element shows its target, a miss outlines the tappable elements, steps without an element are buttons, Play from here, Restart, Esc and Close; writes nothing";

const FIXTURE = join(fileURLToPath(new URL(".", import.meta.url)), "..", "fixtures", "canvas-view");
const CANVAS = "app.canvas";
const PLAY = ".canvas-play";
const PLAY_FRAME = ".canvas-play iframe";
// Play's own Close (the window's title bar has a Close button too).
const PLAY_CLOSE = '.canvas-play-bar button[aria-label="Close"]';

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const gitStatus = (directory) =>
  spawnSync("git", ["status", "--porcelain", "--untracked-files=all"], { cwd: directory, encoding: "utf8" }).stdout;

const pause = (window, milliseconds) => window.evaluate(`new Promise((resolve) => setTimeout(resolve, ${String(milliseconds)}))`);

/** What Play shows: the shown screen, the flow's names, the step buttons, outlines and frame counts. */
const playState = (window) =>
  window.evaluate(`(() => {
    const play = document.querySelector(${JSON.stringify(PLAY)});
    if (play === null) return null;
    return {
      shown: play.querySelector(".canvas-play-screen")?.dataset.nodeId ?? null,
      flow: [...play.querySelectorAll(".canvas-play-flow-screen")].map((item) => ({ id: item.dataset.nodeId, current: item.getAttribute("aria-current") === "step" })),
      buttons: [...play.querySelectorAll(".canvas-play-steps button")].map((button) => ({ step: button.dataset.stepId, label: button.textContent, disabled: button.disabled })),
      outlines: play.querySelectorAll(".canvas-play-outline").length,
      playFrames: play.querySelectorAll("iframe").length,
      canvasFrames: document.querySelectorAll(".canvas-stage iframe").length,
      back: play.querySelector('button[aria-label="Back"]')?.disabled ?? null,
    };
  })()`);

/** Waits until Play shows `screen` with its frame loaded. */
async function waitForShown(window, screen) {
  await window.waitUntil(`Play to show ${screen}`, async () => (await playState(window))?.shown === screen, { timeout: 10_000 });
  await window.waitUntil(`${screen}'s frame to load`, () =>
    window.evaluateInFrame(PLAY_FRAME, `document.readyState === "complete" && document.body !== null`).catch(() => false),
  { timeout: 15_000 });
}

/** The window point of `selector` inside Play's frame (the frame is scaled to fit), or of a frame point `at`. */
async function framePoint(window, selector, at = null) {
  const inner =
    at ??
    (await window.evaluateInFrame(PLAY_FRAME, `(() => {
      const box = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
      return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    })()`));
  const frame = await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(PLAY_FRAME)});
    const box = frame.getBoundingClientRect();
    return { left: box.left, top: box.top, scale: box.width / frame.offsetWidth };
  })()`);
  return { x: frame.left + inner.x * frame.scale, y: frame.top + inner.y * frame.scale };
}

/**
 * Clicks `selector` in Play's frame until Play shows `target`: the frame holds the play tool only
 * once its probe is ready, and a click before that reaches the design.
 */
async function clickStep(window, selector, target) {
  await window.waitUntil(`a click on ${selector} to show ${target}`, async () => {
    const point = await framePoint(window, selector);
    await window.clickAt(point.x, point.y);
    await pause(window, 250);
    return (await playState(window))?.shown === target;
  }, { timeout: 15_000 });
}

/** Opens Play with the canvas bar's Play button and waits for the start screen. */
async function startPlay(window) {
  await window.clickByName("Play", { role: "button" });
  await waitForShown(window, "welcome");
}

/** Jumps the canvas to a section from the Sections menu. */
async function showSection(window, label) {
  await window.click('.canvas-bar .design-bar-text-button[aria-haspopup="menu"]:first-child');
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, label);
  await pause(window, 600);
}

/** Play at the start screen, then a miss with its outlines, as screenshots named for `appearance` and `width`. */
async function screenshotPlay(window, appearance, width) {
  await window.emulateViewport(width, 800);
  await startPlay(window);
  // Wait until the probe holds the play tool: a miss then outlines the start element.
  await window.waitUntil("a miss to outline the start element", async () => {
    const point = await framePoint(window, null, { x: 24, y: 120 });
    await window.clickAt(point.x, point.y);
    await pause(window, 80);
    return (await playState(window)).outlines > 0;
  }, { timeout: 15_000 });
  await window.screenshot(`${appearance}-${String(width)}-missed`);
  await window.waitUntil("the outlines to go", async () => (await playState(window)).outlines === 0, { timeout: 3_000 });
  await window.screenshot(`${appearance}-${String(width)}-play`);
  const state = await playState(window);
  check(state.canvasFrames === 0 && state.playFrames === 1, `While Play shows, ${String(state.canvasFrames)} canvas screens run live beside Play's ${String(state.playFrames)}.`);
  const clipped = await window.truncatedTexts(".canvas-play-bar button");
  check(clipped.length === 0, `Play's bar cuts off ${JSON.stringify(clipped)} at ${String(width)} px.`);
  await window.click(PLAY_CLOSE);
  await window.waitUntil("Play to close", async () => (await playState(window)) === null);
}

export async function run(app) {
  const { window } = app;
  const specification = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  cpSync(FIXTURE, specification, { recursive: true });
  const before = gitStatus(app.projectDirectory);
  const canvasBytes = readFileSync(join(specification, CANVAS), "utf8");
  await window.emulateViewport(1400, 800);
  await addFixtureProject(app);
  await window.setAppearance("Light");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(".canvas-stage", { timeout: 20_000 });
  await window.waitUntil("the canvas's screens", () => window.evaluate(`document.querySelectorAll(".canvas-screen").length === 6`), { timeout: 20_000 });

  // SCN-561: Play starts on the start screen with its section's screens named above it.
  await startPlay(window);
  const started = await playState(window);
  check(
    JSON.stringify(started.flow.map((item) => item.id)) === JSON.stringify(["welcome", "sign-in", "verify"]) && started.flow[0].current,
    `Play names ${JSON.stringify(started.flow)} above the start screen; expected the Sign in section's three screens with Welcome current.`,
  );
  check(started.back === true, "Back is enabled on the first screen.");
  check(started.buttons.length === 0, `The start screen lists step buttons ${JSON.stringify(started.buttons)}; its one step has a start element.`);

  // A click on the step's start element (Get started) shows Sign in.
  await clickStep(window, "#start", "sign-in");
  await waitForShown(window, "sign-in");
  check((await playState(window)).flow.find((item) => item.current)?.id === "sign-in", "The flow does not mark Sign in as shown.");

  // A click on nothing that starts a step outlines Continue for a moment.
  await window.waitUntil("a miss to outline Continue", async () => {
    const point = await framePoint(window, "h1");
    await window.clickAt(point.x, point.y);
    await pause(window, 80);
    return (await playState(window)).outlines === 1;
  }, { timeout: 10_000 });
  check((await playState(window)).shown === "sign-in", "A miss changed the shown screen.");
  await window.screenshot("01-missed-outlines");
  await window.waitUntil("the outlines to go", async () => (await playState(window)).outlines === 0, { timeout: 3_000 });

  // Back returns to Welcome; the flow's names jump to a screen.
  await window.clickByName("Back", { role: "button" });
  await waitForShown(window, "welcome");
  await window.click('.canvas-play-flow-screen[data-node-id="verify"]');
  await waitForShown(window, "verify");
  // Verify's step names a start element the screen does not have: it is a button.
  await window.waitUntil("Verify's step to be a button", async () => {
    const buttons = (await playState(window)).buttons;
    return buttons.length === 1 && buttons[0].step === "step-verified" && buttons[0].label === "Verified →";
  });
  await window.screenshot("02-step-button");
  await window.click('.canvas-play-steps button[data-step-id="step-verified"]');
  await waitForShown(window, "cart");

  // Esc pressed with the focus inside the screen leaves Play; the focus goes back to Play.
  await window.evaluateInFrame(PLAY_FRAME, `document.querySelector("#checkout").focus()`);
  await window.press("Escape");
  await window.waitUntil("Esc to leave Play", async () => (await playState(window)) === null);
  check(
    await window.evaluate(`document.activeElement?.textContent === "Play"`),
    "Leaving Play did not give the focus back to the Play button.",
  );

  // Play from here: the payment screen's context menu; its step without a start element is a button.
  await showSection(window, "Checkout");
  const payment = await window.evaluate(`(() => {
    const box = document.querySelector('.canvas-screen[data-node-id="payment"]').getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  })()`);
  await window.rightClickAt(payment.x, payment.y);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Play from here");
  await waitForShown(window, "payment");
  const fromHere = await playState(window);
  check(
    JSON.stringify(fromHere.flow.map((item) => item.id)) === JSON.stringify(["cart", "payment", "payment-failed"]),
    `Play from here names ${JSON.stringify(fromHere.flow)}; expected the Checkout section's screens.`,
  );
  check(
    fromHere.buttons.length === 1 && fromHere.buttons[0].label === "Card declined →" && !fromHere.buttons[0].disabled,
    `The payment screen lists ${JSON.stringify(fromHere.buttons)}; expected the button "Card declined →".`,
  );
  await window.screenshot("03-play-from-here");
  await window.click('.canvas-play-steps button[data-step-id="step-declined"]');
  await waitForShown(window, "payment-failed");
  await window.waitUntil("the failed state's error sheet", async () =>
    (await window.evaluateInFrame(PLAY_FRAME, `getComputedStyle(document.getElementById("error-sheet")).display`)) === "block",
  );
  await window.screenshot("04-payment-failed");
  // Restart returns to the screen Play started on.
  await window.clickByName("Restart", { role: "button" });
  await waitForShown(window, "payment");
  check((await playState(window)).back === true, "Restart kept the way back.");
  await window.click(PLAY_CLOSE);
  await window.waitUntil("Close to leave Play", async () => (await playState(window)) === null);
  await window.waitUntil("the canvas's screens to run live again", () => window.evaluate(`document.querySelectorAll(".canvas-stage iframe").length > 0`));

  // Light and dark at 1400 and 900 px; P with the canvas focused starts Play too.
  await screenshotPlay(window, "light", 1400);
  await screenshotPlay(window, "light", 900);
  await window.setAppearance("Dark");
  await openCanvasDocument(window, CANVAS);
  await window.waitForSelector(".canvas-stage");
  await window.click(".canvas-stage");
  await window.press("p");
  await waitForShown(window, "welcome");
  await window.click(PLAY_CLOSE);
  await window.waitUntil("Play to close", async () => (await playState(window)) === null);
  await screenshotPlay(window, "dark", 1400);
  await screenshotPlay(window, "dark", 900);
  await window.setAppearance("Light");

  // Play wrote nothing.
  check(gitStatus(app.projectDirectory) === before, "Play changed the project's files.");
  check(readFileSync(join(specification, CANVAS), "utf8") === canvasBytes, "Play changed the canvas's bytes.");
  await window.emulateViewport(null);
}
