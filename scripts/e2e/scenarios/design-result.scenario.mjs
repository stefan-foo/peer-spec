// A design request cooks at its place, then writes directly and offers Applied > Undo.
// Screenshots at 1400 and 900 px in both appearances.
import { randomUUID } from "node:crypto";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  FIXTURE_SPECIFICATION,
  PANEL_THREAD,
  addFixtureProject,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";
import {
  DESIGN_BAR,
  chooseMenuEntry,
  DESIGN_FRAME,
  DIALOG,
  DIALOG_FIELD,
  clickDialogField,
  SELECT,
  dialogState,
  enterDesignMode,
  inDesign,
  installSelectFixture,
  openDesign,
  pickElement,
} from "./design-steps.mjs";

export const name = "design-result";
export const description = "a design request's cooking marker, directly applied result, Applied popover and exact Undo";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-select", "designs", "select.html");
const ORIGINAL = readFileSync(FIXTURE, "utf8");
const CHANGED = ORIGINAL.replace(
  '<button id="pay" type="button">Pay</button>',
  '<button id="pay" type="button" style="background:#2563eb;color:#fff;border:0;border-radius:8px">Pay</button>',
);
const BAR = ".design-result-bar";
const CARD = `${PANEL_THREAD} .proposal-card`;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const turnStarts = (requests) =>
  existsSync(requests) ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')) : [];

/** The specification's discussions, oldest first. */

const messagesOf = async (window, conversationId) => (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages;

/** The result bar: its label, buttons and text, or null when none is drawn. */
const shownBar = (window) =>
  window.evaluate(`(() => {
    const bar = document.querySelector(${JSON.stringify(BAR)});
    if (bar === null) return null;
    const rect = bar.getBoundingClientRect();
    return {
      label: bar.getAttribute("aria-label"),
      buttons: [...bar.querySelectorAll("button")].map((button) => ({ label: button.textContent.trim() || button.getAttribute("aria-label"), disabled: button.disabled, title: button.title })),
      inside: rect.left >= 0 && rect.top >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight,
    };
  })()`);

/** The design bar's Applied chip (SPEC-034 D6) and its popover's buttons, or null when no chip is drawn. */
const appliedChip = (window) =>
  window.evaluate(`(() => {
    const chip = [...document.querySelectorAll(".design-bar button, .design-floating-bar button")].find((button) => button.textContent.trim() === "Applied");
    if (chip === undefined) return null;
    const rect = chip.getBoundingClientRect();
    const popover = document.querySelector('.design-popover[aria-label="Applied by your agent"]');
    return {
      expanded: chip.getAttribute("aria-expanded") === "true",
      inside: rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth,
      buttons: popover === null ? null : [...popover.querySelectorAll("button")].map((button) => button.textContent.trim()),
    };
  })()`);

/** Opens the Applied chip's popover unless it is open. */
async function openApplied(window) {
  await window.waitUntil("the Applied popover", async () => {
    const chip = await appliedChip(window);
    if (chip !== null && chip.buttons !== null) return true;
    if (chip !== null && !chip.expanded) {
      await window.evaluate(`[...document.querySelectorAll(".design-bar button, .design-floating-bar button")].find((button) => button.textContent.trim() === "Applied")?.click()`);
    }
    return false;
  }, { timeout: 20_000 });
}

/** A running request leaves its status in Discussions rather than covering the design. */
const assertNoCookingOverlay = async (window) => {
  check(await window.evaluate(`document.querySelector(".design-cooking") === null`), "A cooking overlay covers the design.");
  check(await window.evaluate(`[...document.querySelectorAll('.design-mark[data-kind="discussion"]:not([data-area])')].every((mark) => getComputedStyle(mark).borderTopWidth === "0px")`),
    "A posted comment still frames its element while the agent works.");
};

/** The window coordinates of the centre of the element `selector`. */
const centreOf = (window, selector) =>
  window.evaluate(`(() => { const rect = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [rect.left + rect.width / 2, rect.top + rect.height / 2]; })()`);

/** The design's outlines of the agent's changes. */
const outlines = (window) => window.evaluate(`document.querySelectorAll('.design-mark[data-kind="added"]').length`);

/** Waits for the result bar of a pending result: Keep, Discard and the "…" menu with Try again and Changes. */

/** Clicks the enabled bar button whose label is `label`. */

/** Opens the result bar's "…" menu. */

/** Chooses `label` (Try again, Changes) in the result bar's "…" menu. */

/** The "n more results" heading of the bar's "…" menu, or null when the screen has no older result (or no bar). */

/** The status and place lines of the panel's rows, newest activity first. */
async function rows(window) {
  await showPanelList(window);
  return window.evaluate(`[...document.querySelectorAll(".discussion-row")].map((row) => ({
    title: row.querySelector(".discussion-row-title")?.textContent ?? "",
    status: row.querySelector(".discussion-row-status [aria-hidden]")?.textContent ?? null,
    place: row.querySelector(".discussion-row-place")?.textContent.replace(/[\u2066-\u2069]/g, "") ?? null,
  }))`);
}

/** Waits until the row whose title contains `title` matches `predicate`. */
async function waitForRow(window, title, description, predicate) {
  return window.waitUntil(description, async () => {
    const row = (await rows(window)).find((candidate) => candidate.title.includes(title));
    return row !== undefined && predicate(row) ? row : null;
  }, { timeout: 30_000 });
}

/** The design bar's Undo: whether it is off and what its tooltip says. */
const toolState = (window, label) =>
  window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(DESIGN_BAR)} + ' button[aria-label="' + ${JSON.stringify(label)} + '"]');
    if (button === null) return null;
    const tip = (button.getAttribute("aria-describedby") ?? "").split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" ");
    return { disabled: button.disabled, tip };
  })()`);

/** Selects the design element `selector` and sends `words` to your agent. */
async function request(window, selector, quote, words) {
  await showPanelList(window);
  // The design may be reloading after its file changed.
  await window.waitUntil(`${selector} in the design`, () => inDesign(window, `document.querySelector(${JSON.stringify(selector)}) !== null`).catch(() => false), { timeout: 20_000 });
  await pickElement(window, selector, `the dialog on ${selector}`, async () => (await dialogState(window))?.quote.includes(quote) ?? false);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
  await setRecipient(window, DIALOG, "own_agent");
  await clickDialogField(window);
  await window.type(words);
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(words)})`));
  await window.press("Enter");
  await window.waitUntil("the request to post", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 20_000 });
}

/** Shows the select design in design mode with the Discussions panel pinned (after a restart it may already show). */
async function openSelect(window) {
  const restored = await window
    .waitUntil("the design shown before", () => window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}) !== null && document.body.innerText.includes(${JSON.stringify(SELECT)})`), { timeout: 10_000 })
    .then(() => true, () => false);
  if (!restored) await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);
}

/** Screenshots of the current state at 1400 and 900 px, light and dark; `ready` waits after each resize. */
async function shotsAtSizes(window, label, ready) {
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await pause(400);
      await ready();
      await window.screenshot(`${label}-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");
}

/** Whether the shown design's pay button is the agent's (blue) one. */
const payIsBlue = (window) => inDesign(window, `document.getElementById("pay")?.getAttribute("style")?.includes("#2563eb") ?? false`);

export async function run(app) {
  let { window } = app;
  installSelectFixture(app.projectDirectory);
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  const designFile = join(folder, SELECT);
  const read = () => readFileSync(designFile, "utf8");
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  const release = join(app.runDirectory, "release-turn");
  await installFakeProvider(app, "Made the pay button blue.", { requests, releaseFile: release, workspaceSteps: [{ write: { path: SELECT, contents: CHANGED } }] });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await openSelect(window);

  // While the held request cooks, its row shows the status without a cooking overlay on the design.
  await request(window, "#pay", "Button “Pay”", "Make it blue");
  check((await shownBar(window)) === null, "A result bar shows while the request still cooks.");
  await waitForRow(window, "Make it blue", "the row to read Cooking", (row) => row.status === "Cooking");
  await assertNoCookingOverlay(window);
  await shotsAtSizes(window, "01-cooking", async () => {
    await waitForRow(window, "Make it blue", "the row to keep its Cooking status", (row) => row.status === "Cooking");
    await assertNoCookingOverlay(window);
  });

  writeFileSync(release, "");
  await window.waitUntil("the Applied chip", async () => (await appliedChip(window)) !== null, { timeout: 60_000 });
  check(read() === CHANGED, "Auto-accept did not apply the design.");
  check((await shownBar(window)) === null, "A result bar floats over the applied design.");
  check((await outlines(window)) === 0, "The applied change is outlined before the chip is opened.");
  await openApplied(window);
  check((await outlines(window)) > 0, "The applied change is not outlined while the popover is open.");
  const applied = await appliedChip(window);
  check(applied.inside && applied.buttons.includes("Undo") && applied.buttons.includes("Changes"), `The Applied popover reads ${JSON.stringify(applied)}.`);
  await shotsAtSizes(window, "08-applied", () => openApplied(window));
  await openApplied(window);
  await window.evaluate(`[...document.querySelectorAll('.design-popover[aria-label="Applied by your agent"] button')].find((button) => button.textContent.trim() === "Undo")?.click()`);
  await window.waitUntil("the design to be reverted", () => read() === ORIGINAL, { timeout: 30_000 });
  await window.waitUntil("the Applied chip to go", async () => (await appliedChip(window)) === null, { timeout: 30_000 });
  await window.screenshot("09-reverted");
}
