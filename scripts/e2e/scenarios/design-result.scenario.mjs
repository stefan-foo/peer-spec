// SPEC-024 T5.6 (REQ-229, SCN-552, SCN-553, SCN-574, SCN-577, SCN-582, SCN-584, SCN-585, SCN-587 cooking): an
// agent's result in place. A design request's row reads Cooking while the turn runs, without a
// cooking overlay on the design; its result then shows on the screen with the changed element outlined and
// Keep and Discard (Try again and Changes are in the bar's "…" menu), the row reads Ready, and Undo is off with "Keep or discard the result
// first" (SCN-574). Keep writes the file (SCN-552); Discard leaves it (row "· Discarded"); Try again rejects the
// result and starts exactly one turn on the same request without a new message, whose
// proposal shows as a new result (SCN-585). A newer result rejected in its change card leaves the screen and the
// older one shows again; after a restart it still shows (SCN-582). With the file changed since, Keep opens the
// refreshed change ("Keep the refreshed change") and keeps both edits (SCN-577, the change made outside the app
// because direct edits are off while a result shows); a result that also changes `requirements.md` opens "Keep
// the design and 1 more file" first (SCN-553). With auto-accept on the design bar shows an "Applied" chip and no
// result bar; its popover "Applied by your agent" has Undo and Changes, the change is outlined while it is open,
// and Undo restores the file (SCN-584, SPEC-034 D6). Needs fake-codex.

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
export const description =
  "an agent's result in place: the running status stays in Discussions without a cooking overlay; Keep, Discard, Try again (in the bar's … menu), a result rejected in its card, restart, Keep of a changed file and of other files, the Applied chip with Undo";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-select", "designs", "select.html");
const ORIGINAL = readFileSync(FIXTURE, "utf8");
const CHANGED = ORIGINAL.replace(
  '<button id="pay" type="button">Pay</button>',
  '<button id="pay" type="button" style="background:#2563eb;color:#fff;border:0;border-radius:8px">Pay</button>',
);
const BAR = ".design-result-bar";
const CARD = `${PANEL_THREAD} .proposal-card`;
const KEPT_ELSEWHERE = '<h1 id="title">Checkout now</h1>';

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const turnStarts = (requests) =>
  existsSync(requests) ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')) : [];

/** The specification's discussions, oldest first. */
async function discussions(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  return page.items;
}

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
async function waitForResult(window, description) {
  return window.waitUntil(description, async () => {
    const bar = await shownBar(window);
    if (bar === null || bar.label !== "Your agent’s result") return null;
    const labels = bar.buttons.map((button) => button.label);
    return ["Discard", "More result actions"].every((label) => labels.includes(label)) && labels.some((label) => label.startsWith("Keep")) ? bar : null;
  }, { timeout: 60_000 });
}

/** Clicks the enabled bar button whose label is `label`. */
async function clickBar(window, label) {
  await window.waitUntil(`${label} on the result bar`, () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${BAR} button`)})].find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)} && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 20_000 });
}

/** Opens the result bar's "…" menu. */
async function openBarMenu(window) {
  await window.click(`${BAR} button[aria-label="More result actions"]`);
  await window.waitForSelector('[role="menu"]');
}

/** Chooses `label` (Try again, Changes) in the result bar's "…" menu. */
async function chooseBarMenuEntry(window, label) {
  await openBarMenu(window);
  await chooseMenuEntry(window, label);
}

/** The "n more results" heading of the bar's "…" menu, or null when the screen has no older result (or no bar). */
async function moreResultsHeading(window) {
  if ((await shownBar(window)) === null) return null;
  await openBarMenu(window);
  const heading = await window.evaluate(`document.querySelector('[role="menu"] .ps-menu-header')?.textContent ?? null`);
  await window.press("Escape");
  await window.waitUntil("the result menu to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  return heading;
}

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
  const requirementsFile = join(folder, "requirements.md");
  const read = () => readFileSync(designFile, "utf8");
  const reset = async (contents = ORIGINAL) => {
    writeFileSync(designFile, contents);
    await window.waitUntil("the design to show the file again", async () => !(await payIsBlue(window).catch(() => true)), { timeout: 20_000 });
  };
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

  // SCN-552: the result shows in place with its outline and bar; the row reads Ready; the file is unchanged.
  writeFileSync(release, "");
  const first = await waitForResult(window, "the first result's bar");
  check(first.inside, "The result bar leaves the window.");
  await window.waitUntil("the agent's version on screen", () => payIsBlue(window), { timeout: 20_000 });
  check((await outlines(window)) > 0, "The changed element is not outlined.");
  check(read() === ORIGINAL, "Showing the result changed the file.");
  await waitForRow(window, "Make it blue", "the row to read Ready", (row) => row.status === "Ready");

  // SCN-574: direct edits wait for the decision.
  const undo = await toolState(window, "Undo");
  const tweaks = await toolState(window, "Tweaks");
  check(undo?.disabled === true && tweaks?.disabled === true, `Undo and Tweaks read ${JSON.stringify({ undo, tweaks })} while a result shows.`);
  await window.hoverAt(...(await centreOf(window, `${DESIGN_BAR} button[aria-label="Undo"]`)));
  await window.waitUntil("Undo's reason", () => window.evaluate(`document.body.innerText.includes("Keep or discard the result first")`), { timeout: 5_000 });
  await shotsAtSizes(window, "02-result", () => waitForResult(window, "the result bar after the resize"));

  // Keep writes the agent's version; the bar leaves and the row reads Kept.
  await clickBar(window, "Keep");
  await window.waitUntil("the kept design on disk", () => read() === CHANGED, { timeout: 30_000 });
  await window.waitUntil("the bar to leave", async () => (await shownBar(window)) === null, { timeout: 20_000 });
  await waitForRow(window, "Make it blue", "the row to read Kept", (row) => row.place?.endsWith("· Kept") ?? false);
  await window.hoverAt(0, 300);
  await window.hoverAt(...(await centreOf(window, `${DESIGN_BAR} button[aria-label="Undo"]`)));
  await pause(1_000);
  check(!(await window.evaluate(`document.body.innerText.includes("Keep or discard the result first")`)), "Undo still waits for a decision after Keep.");
  await reset();

  // Discard rejects it and leaves the file; the row reads Discarded.
  await request(window, "#pay", "Button “Pay”", "Make it blue again");
  await waitForResult(window, "the second result's bar");
  await clickBar(window, "Discard");
  await window.waitUntil("the bar to leave after Discard", async () => (await shownBar(window)) === null, { timeout: 20_000 });
  check(read() === ORIGINAL, "Discard changed the file.");
  await waitForRow(window, "Make it blue again", "the row to read Discarded", (row) => row.place?.endsWith("· Discarded") ?? false);

  // SCN-585: Try again rejects the result, cooks again on the same request and shows the new result.
  await request(window, "#pay", "Button “Pay”", "Make it a blue pill");
  await waitForResult(window, "the third result's bar");
  const thirdId = (await discussions(window, specification.id)).find((item) => item.title.includes("Make it a blue pill"))?.id;
  check(thirdId !== undefined, "The third request has no discussion.");
  const messagesBefore = (await messagesOf(window, thirdId)).filter((message) => message.author === "LocalHuman").length;
  const turnsBefore = turnStarts(requests);
  rmSync(release);
  await chooseBarMenuEntry(window, "Try again");
  // The frame shows the saved file again after the result is rejected.
  await window.waitUntil("the screen to show the saved file after Try again", async () => !(await payIsBlue(window).catch(() => true)), { timeout: 20_000 });
  await waitForRow(window, "Make it a blue pill", "the row to read Cooking again", (row) => row.status === "Cooking");
  check((await shownBar(window)) === null, "The rejected result's bar stays after Try again.");
  await assertNoCookingOverlay(window);
  await window.screenshot("03-try-again-cooking");
  writeFileSync(release, "");
  await waitForResult(window, "the new result after Try again");
  const turnsAfter = turnStarts(requests);
  check(turnsAfter.length === turnsBefore.length + 1, `${String(turnsAfter.length - turnsBefore.length)} turns started on Try again; expected 1.`);
  check(turnsAfter.at(-1).includes("Make it a blue pill"), "The new turn does not act on the same request's words.");
  const messagesAfter = (await messagesOf(window, thirdId)).filter((message) => message.author === "LocalHuman").length;
  check(messagesAfter === messagesBefore, `Try again posted ${String(messagesAfter - messagesBefore)} messages.`);

  // SCN-582: a newer result rejected in its change card leaves the screen; the older one shows again.
  await request(window, "#total", "Paragraph", "Make the total bold");
  await window.waitUntil("the newer result with the older one in its menu", async () => {
    return (await moreResultsHeading(window)) === "1 more result";
  }, { timeout: 60_000 });
  await window.screenshot("04-two-results");
  await chooseBarMenuEntry(window, "Changes");
  await window.waitForSelector(CARD, { timeout: 20_000 });
  await window.waitUntil("Reject on the card", () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].find((candidate) => candidate.textContent.trim() === "Reject" && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 20_000 });
  await window.waitUntil("the older result to show again alone", async () => {
    return (await shownBar(window)) !== null && (await moreResultsHeading(window)) === null;
  }, { timeout: 30_000 });
  check(read() === ORIGINAL, "Rejecting in the card changed the file.");
  await waitForRow(window, "Make the total bold", "the rejected row to read Discarded", (row) => row.place?.endsWith("· Discarded") ?? false);

  // The next provider also changes requirements.md (SCN-553); it runs from the restart on.
  await chooseBarMenuEntry(window, "Hide preview");
  await window.waitUntil("the saved design without the result bar", async () =>
    (await shownBar(window)) === null && !(await payIsBlue(window).catch(() => true)));
  check(read() === ORIGINAL, "Hiding the preview changed the saved file.");

  const requirements = readFileSync(requirementsFile, "utf8");
  const requirementsAfter = `${requirements.trimEnd()}\n\nThe pay button is blue.\n`;
  await installFakeProvider(app, "Made the pay button blue and noted it.", {
    requests,
    fileName: "provider-two",
    workspaceSteps: [{ write: { path: SELECT, contents: CHANGED } }, { write: { path: "requirements.md", contents: requirementsAfter } }],
  });

  // SCN-582: the pending result survives a restart and its bar shows again when its screen opens.
  await app.restart();
  window = app.window;
  await openSelect(window);
  await waitForResult(window, "the result after the restart");
  await window.waitUntil("the agent's version after the restart", () => payIsBlue(window), { timeout: 20_000 });
  await window.screenshot("05-after-restart");

  // SCN-577: the file changed since; Keep opens the refreshed change and keeps both edits.
  writeFileSync(designFile, ORIGINAL.replace('<h1 id="title">Checkout</h1>', KEPT_ELSEWHERE));
  await window.waitUntil("Keep… for the changed file", async () => (await shownBar(window))?.buttons.some((button) => button.label === "Keep…") ?? false, { timeout: 30_000 });
  await clickBar(window, "Keep…");
  await window.waitForName("Keep the refreshed change", { role: "dialog" });
  await pause(2_000);
  await window.screenshot("06-keep-refreshed");
  await acceptInDialog(window);
  await window.waitUntil("both edits on disk", () => read().includes(KEPT_ELSEWHERE) && read().includes("#2563eb"), { timeout: 30_000 });
  await closeDialog(window);
  await reset();

  // SCN-553: a result that also changes requirements.md opens the full review first with "and 1 more file".
  await request(window, "#pay", "Button “Pay”", "Make it blue and note it");
  await window.waitUntil("Keep… for the result with another file", async () => {
    const bar = await shownBar(window);
    return bar?.buttons.find((button) => button.label === "Keep…")?.title === "Also changes 1 more file" ? bar : null;
  }, { timeout: 60_000 });
  await clickBar(window, "Keep…");
  await window.waitForName("Keep the design and 1 more file", { role: "dialog" });
  await pause(2_000);
  await window.screenshot("07-keep-more-files");
  await acceptInDialog(window);
  await window.waitUntil("both files on disk", () => read() === CHANGED && readFileSync(requirementsFile, "utf8") === requirementsAfter, { timeout: 30_000 });
  await closeDialog(window);
  writeFileSync(requirementsFile, requirements);
  await reset();

  // SCN-584, SPEC-034 D6, SPEC-035 D5: with Apply directly the agent edits in place, the design bar shows the
  // Applied chip and no bar floats over the design; its popover offers Undo and Changes and outlines the change;
  // Undo (of the turn change) restores the file.
  await invoke(window, "save_default_specification_changes", { specification_changes: "apply_directly" });
  await request(window, "#back", "Button “Back”", "Make pay blue for me");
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
  writeFileSync(requirementsFile, requirements);
  await window.screenshot("09-reverted");
}

/** Accepts the open review with its toolbar's Accept all. */
async function acceptInDialog(window) {
  await window.waitUntil("Accept in the full review", () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll("dialog[open] .proposal-review-toolbar button")].find((candidate) => candidate.textContent.trim().startsWith("Accept") && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 30_000 });
}

/** Closes the full review once its decision settled. */
async function closeDialog(window) {
  await window.waitUntil("the full review to close", () =>
    window.evaluate(`(() => {
      const dialog = document.querySelector("dialog[open]");
      if (dialog === null) return true;
      [...dialog.querySelectorAll(".proposal-review-toolbar button")].find((button) => button.textContent.trim() === "Close" && !button.disabled)?.click();
      return false;
    })()`), { timeout: 20_000 });
}
