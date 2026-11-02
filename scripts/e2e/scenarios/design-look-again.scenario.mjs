// SPEC-024 T5.4/T5.5 (REQ-185, SCN-479, SCN-480, SCN-481, SCN-581): the look-again pass. A design request to
// your agent whose turn changed the screen gets a message from "Peer Spec" ("How it looks at ‹w› × ‹h›") with
// the agent's copy rendered as a picture, and exactly one more turn of the same agent; no second pass follows
// and the change card stays one (SCN-479). It works with the main window minimised (the off-screen capture
// window keeps painting) and never takes the focus. The switch is in the dialog's model menu and in the tray;
// off, no message and no extra turn, and it stays off after a restart (SCN-480). A host that never answers
// (debug-only `PEER_SPEC_DEBUG_LOOK_AGAIN_UNANSWERED`) shows "Couldn't look at the result: No window could
// render it" after 30 s and starts no turn (SCN-481); a check pending when the app quits is skipped on the
// next start with "Peer Spec closed before it could look" (SCN-581). Production painting
// (`PEER_SPEC_E2E_PRODUCTION_PAINTING=1`) for the whole scenario, so the minimised window really is hidden;
// the display must be awake. Needs the fake-codex binary.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { PANEL_THREAD, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";
import { DESIGN_FRAME, DIALOG, DIALOG_FIELD, SELECT, TRAY, chooseSelectionMenuEntry, dialogState, enterDesignMode, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-look-again";
export const description =
  "the look-again pass: a Peer Spec picture message and one more turn (also with the window minimised), the switch off and remembered, an unanswered check skipped after 30 s, a check pending at quit skipped on start";
export const productionPainting = true;

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-select", "designs", "select.html");
const CHANGED = readFileSync(FIXTURE, "utf8").replace(
  '<button id="pay" type="button">Pay</button>',
  '<button id="pay" type="button" style="background:#2563eb;color:#fff;border:0;border-radius:8px">Pay</button>',
);
const UNANSWERED = "PEER_SPEC_DEBUG_LOOK_AGAIN_UNANSWERED";
const SWITCH = `${TRAY} .design-tray-look-again [role="switch"]`;
const LOOKED = /^How it looks at (\d+) × (\d+)$/;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const turnStarts = (requests) =>
  existsSync(requests) ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).length : 0;

/** The specification's discussions, oldest first. */
async function discussions(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  return page.items.map((item) => item.id);
}

const messagesOf = async (window, conversationId) => (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages;
const peerSpecMessages = async (window, conversationId) => (await messagesOf(window, conversationId)).filter((message) => message.author === "PeerSpec");

/** Waits for the `index`-th discussion (0-based) to have a Peer Spec message; returns it. */
async function waitForPeerSpec(window, specificationId, index, timeout) {
  return window.waitUntil(`a Peer Spec message in discussion ${String(index + 1)}`, async () => {
    const id = (await discussions(window, specificationId))[index];
    if (id === undefined) return null;
    const found = await peerSpecMessages(window, id);
    return found.length > 0 ? { id, messages: found } : null;
  }, { timeout });
}

async function select(window, selector, quote) {
  await pickElement(window, selector, `the dialog on ${selector}`, async () => (await dialogState(window))?.quote.includes(quote) ?? false, { request: true });
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
}

async function say(window, text) {
  await window.type(text);
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(text)})`));
}

/** Opens the dialog's model menu and returns the look-again entry's checked state. */
async function dialogLookAgain(window) {
  await window.click(`${DIALOG} button.composer-chip[aria-label^="Model:"]`);
  const entryState = () => window.evaluate(`(() => {
    const entry = [...document.querySelectorAll('[role="menu"] [role="menuitemcheckbox"]')].find((item) => item.textContent.includes("Look again at the result"));
    return entry === undefined ? null : { state: entry.getAttribute("aria-checked") };
  })()`);
  const found = await window.waitUntil("the look-again entry in the model menu", entryState, { timeout: 5_000 }).catch(() => null);
  if (found === null) {
    const menus = await window.evaluate(`[...document.querySelectorAll('[role="menu"]')].map((menu) => menu.innerText.replace(/\\s+/g, " ").trim())`);
    await window.screenshot("failed-model-menu");
    throw new StepFailure(`The dialog's model menu has no look-again entry; the open menus read ${JSON.stringify(menus)}.`);
  }
  return found.state;
}

/** Whether the capture window's page still exists. */
async function captureWindowOpen(app) {
  const { targetInfos } = await app.connection.send("Target.getTargets");
  return targetInfos.some((target) => target.url.includes("design-capture.html"));
}

/**
 * Shows the select design in design mode with the Discussions panel pinned. After a restart the app
 * shows the design it showed before, so it is opened only when another document is shown.
 */
async function openSelect(window) {
  const restored = await window
    .waitUntil("the design shown before", () => window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}) !== null && document.body.innerText.includes(${JSON.stringify(SELECT)})`), { timeout: 10_000 })
    .then(() => true, () => false);
  if (!restored) await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);
}

/** What the open thread's transcript shows of its Peer Spec message: name line, text and picture size. */
const shownPeerSpec = (window) =>
  window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, `(() => {
    const message = document.querySelector("article.discussion-message.is-app");
    if (message === null) return null;
    const picture = message.querySelector(".discussion-attachments img");
    return {
      name: message.querySelector("header strong")?.textContent ?? null,
      model: message.querySelector(".discussion-message-meta")?.textContent ?? null,
      text: message.querySelector(".discussion-message-body")?.innerText.trim() ?? null,
      picture: picture && picture.complete ? { width: picture.naturalWidth, height: picture.naturalHeight } : null,
      instructions: message.querySelector(".discussion-instructions") !== null,
    };
  })()`);

export async function run(app) {
  let { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Made the pay button blue.", { requests, workspaceSteps: [{ write: { path: SELECT, contents: CHANGED } }] });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await openSelect(window);

  // SCN-479: the dialog's model menu offers the switch, on by default, for your agent.
  await select(window, "#pay", "Button “Pay”");
  await setRecipient(window, DIALOG, "own_agent");
  const offered = await dialogLookAgain(window);
  check(offered === "true", `The dialog's model menu shows the look-again entry as ${JSON.stringify(offered)}; expected it checked.`);
  await window.screenshot("01-dialog-option");
  await window.press("Escape");
  await window.waitUntil("the model menu to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  if (await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`)) {
    await select(window, "#pay", "Button “Pay”");
  }
  await window.click(DIALOG_FIELD);
  await say(window, "Make it blue");
  const focused = await window.evaluate("document.hasFocus()");
  await window.press("Enter");
  const first = await waitForPeerSpec(window, specification.id, 0, 90_000);
  const [looked] = first.messages;
  check(first.messages.length === 1 && LOOKED.test(looked.body), `The Peer Spec messages read ${JSON.stringify(first.messages.map((message) => message.body))}.`);
  check(looked.attachments.length === 1, `The Peer Spec message has ${String(looked.attachments.length)} pictures; expected 1.`);
  await window.waitUntil("the look-again turn", () => turnStarts(requests) === 2, { timeout: 30_000 });
  if (focused) check(await window.evaluate("document.hasFocus()"), "The look-again pass took the focus from the main window.");
  await window.waitUntil("the capture window to close", async () => !(await captureWindowOpen(app)), { timeout: 15_000 });
  // No second pass: the look-again turn is never checked.
  await pause(8_000);
  check(turnStarts(requests) === 2, `${String(turnStarts(requests))} turns ran; expected the request's and one look-again turn.`);
  check((await peerSpecMessages(window, first.id)).length === 1, "A second Peer Spec message followed the look-again turn.");
  const [, width, height] = LOOKED.exec(looked.body);
  const shown = await window.waitUntil("the Peer Spec message in the transcript", async () => {
    const found = await shownPeerSpec(window).catch(() => null);
    return found?.picture ? found : null;
  }, { timeout: 20_000 });
  check(shown.name === "Peer Spec" && shown.model === null && !shown.instructions, `The transcript shows the Peer Spec message as ${JSON.stringify(shown)}.`);
  check(shown.picture.width === Number(width) && shown.picture.height === Number(height), `The picture is ${JSON.stringify(shown.picture)}; expected ${width} × ${height}.`);
  const cards = await window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} .proposal-card`)}).length`);
  check(cards === 1, `The thread shows ${String(cards)} change cards; expected the one the look-again turn revised.`);
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const viewport of [1400, 900]) {
      await window.emulateViewport(viewport, 820);
      await pause(400);
      await window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, `document.querySelector("article.discussion-message.is-app").scrollIntoView({ block: "center" })`);
      await pause(200);
      await window.screenshot(`02-peer-spec-${appearance.toLowerCase()}-${String(viewport)}`);
    }
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");

  // The same with the main window minimised: the off-screen capture window still paints and captures.
  await showPanelList(window);
  await select(window, "#back", "Button “Back”");
  await setRecipient(window, DIALOG, "own_agent");
  await say(window, "Make it blue as well");
  await window.press("Enter");
  await window.waitUntil("the request to post", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 20_000 });
  const { windowId } = await window.send("Browser.getWindowForTarget");
  await app.connection.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "minimized" } });
  try {
    await window.waitUntil("the main window to be hidden", () => window.evaluate(`document.visibilityState === "hidden"`), { timeout: 10_000 });
    await window.waitUntil("the second look-again turn while minimised", () => turnStarts(requests) === 4, { timeout: 90_000 });
  } finally {
    await app.connection.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
  }
  await window.waitUntil("the window to be visible again", () => window.evaluate(`document.visibilityState === "visible"`), { timeout: 20_000 });
  const second = await waitForPeerSpec(window, specification.id, 1, 10_000);
  check(LOOKED.test(second.messages[0].body) && second.messages[0].attachments.length === 1, `While minimised the Peer Spec message reads ${JSON.stringify(second.messages)}.`);

  // SCN-480: the tray's switch off; no message and no extra turn; still off after a restart.
  await showPanelList(window);
  await select(window, "#total", "Paragraph");
  await setRecipient(window, DIALOG, "own_agent");
  await say(window, "Bigger");
  await chooseSelectionMenuEntry(window, "Another place");
  await window.waitForSelector(SWITCH);
  check((await window.evaluate(`document.querySelector(${JSON.stringify(SWITCH)}).getAttribute("aria-checked")`)) === "true", "The tray's look-again switch is not on by default.");
  await window.click(SWITCH);
  await window.waitUntil("the switch to be off", () => window.evaluate(`document.querySelector(${JSON.stringify(SWITCH)}).getAttribute("aria-checked") === "false"`));
  await window.screenshot("03-tray-switch-off");
  await window.clickByName("Send to agent", { role: "button" });
  await window.waitUntil("the third request's turn", () => turnStarts(requests) === 5, { timeout: 60_000 });
  await window.waitUntil("its answer", async () => {
    const id = (await discussions(window, specification.id))[2];
    return id !== undefined && (await messagesOf(window, id)).some((message) => typeof message.author === "object");
  }, { timeout: 30_000 });
  await pause(8_000);
  const third = (await discussions(window, specification.id))[2];
  check((await peerSpecMessages(window, third)).length === 0, "A request with the switch off got a Peer Spec message.");
  check(turnStarts(requests) === 5, "A request with the switch off got a look-again turn.");

  await app.restart();
  window = app.window;
  await openSelect(window);
  // The newest pending result's bar (SPEC-024 T5.6) sits under #total, over the buttons.
  await select(window, "#title", "Checkout");
  await setRecipient(window, DIALOG, "own_agent");
  await say(window, "Rounder");
  await chooseSelectionMenuEntry(window, "Another place");
  await window.waitForSelector(SWITCH);
  check((await window.evaluate(`document.querySelector(${JSON.stringify(SWITCH)}).getAttribute("aria-checked")`)) === "false", "The look-again switch is on again after a restart.");
  await window.click(SWITCH);
  await window.waitUntil("the switch to be on", () => window.evaluate(`document.querySelector(${JSON.stringify(SWITCH)}).getAttribute("aria-checked") === "true"`));

  // SCN-481: a host that never answers: after 30 s the core skips the check and no turn starts.
  process.env[UNANSWERED] = "1";
  try {
    await app.restart();
    window = app.window;
    await openSelect(window);
    await window.waitForSelector(TRAY);
    await window.clickByName("Send to agent", { role: "button" });
    await window.waitUntil("the fourth request's turn", () => turnStarts(requests) === 6, { timeout: 60_000 });
    const timedOut = await waitForPeerSpec(window, specification.id, 3, 60_000);
    check(timedOut.messages[0].body === "Couldn't look at the result: No window could render it", `The skipped check reads ${JSON.stringify(timedOut.messages[0].body)}.`);
    await pause(5_000);
    check(turnStarts(requests) === 6, "A skipped check started a turn.");

    // SCN-581: quit while a check is pending; the next start skips it with its reason.
    await showPanelList(window);
    await select(window, "#back", "Button “Back”");
    await setRecipient(window, DIALOG, "own_agent");
    await say(window, "Darker");
    await window.press("Enter");
    await window.waitUntil("the fifth request's answer", async () => {
      const id = (await discussions(window, specification.id))[4];
      return id !== undefined && (await messagesOf(window, id)).some((message) => typeof message.author === "object");
    }, { timeout: 60_000 });
    await pause(1_000);
  } finally {
    delete process.env[UNANSWERED];
  }
  await app.restart();
  window = app.window;
  const fifth = (await discussions(window, specification.id))[4];
  const closed = await peerSpecMessages(window, fifth);
  check(closed.length === 1 && closed[0].body === "Couldn't look at the result: Peer Spec closed before it could look", `After the restart the pending check reads ${JSON.stringify(closed.map((message) => message.body))}.`);
  await pause(5_000);
  check(turnStarts(requests) === 7, `${String(turnStarts(requests))} turns ran; a check skipped at start must start none.`);
}
