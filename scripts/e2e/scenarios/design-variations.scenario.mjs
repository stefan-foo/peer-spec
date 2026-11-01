// SPEC-024 T5.7 (REQ-230, SCN-554, SCN-555): variations. Variations in the selection dialog's strip sends a
// request for three alternatives of the selected button; the agent (fake-codex) writes them in its place inside
// the variation markup. The look-again pass posts one Peer Spec message with a picture of each alternative. The
// result then shows alternative 1 in place with ‹ 1 / 3 ›, Keep this, Discard, Try again and Changes; › shows
// alternative 2 (the frame never carries the markup); Keep this writes a file holding only alternative 2 without
// any `data-ps-` attribute and starts no agent turn (SCN-554). A Variations request whose agent wrote no markup
// shows an ordinary result that says "No variations found" (SCN-555). Screenshots light and dark at 1400 and
// 900 px. Needs fake-codex.

import { randomUUID } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";
import { DESIGN_FRAME, DIALOG, SELECT, dialogState, enterDesignMode, inDesign, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-variations";
export const description =
  "variations: the strip's Variations and the compact controls' one click, look-again pictures of all three, ‹ n / 3 › in place, Keep this keeps only the chosen alternative with no turn, and \"No variations found\"";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-select", "designs", "select.html");
const ORIGINAL = readFileSync(FIXTURE, "utf8");
const PAY = '<button id="pay" type="button">Pay</button>';
const ALTERNATIVES = [
  '<button id="pay" type="button" style="background:#2563eb;color:#fff;border:0;border-radius:8px">Pay now</button>',
  '<button id="pay" type="button" style="background:#16a34a;color:#fff;border:0;border-radius:999px">Pay securely</button>',
  '<button id="pay" type="button" style="background:#111;color:#fff;border:0;border-radius:4px">Buy now</button>',
];
const VARIED = ORIGINAL.replace(
  PAY,
  `<div data-ps-variants>\n${ALTERNATIVES.map((alternative, index) => `        ${alternative.replace("<button ", `<button data-ps-variant="${String(index + 1)}" `)}`).join("\n")}\n      </div>`,
);
const PLAIN = ORIGINAL.replace(PAY, ALTERNATIVES[0]);
const BAR = ".design-result-bar";
const LABELS = ["Pay now", "Pay securely", "Buy now"];

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
const turnStarts = (requests) =>
  existsSync(requests) ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).length : 0;

/** The result bar: its buttons, the flip's count and its note, or null when none is drawn. */
const shownBar = (window) =>
  window.evaluate(`(() => {
    const bar = document.querySelector(${JSON.stringify(BAR)});
    if (bar === null) return null;
    const rect = bar.getBoundingClientRect();
    return {
      buttons: [...bar.querySelectorAll("button")].map((button) => ({ label: button.textContent.trim() || button.getAttribute("aria-label"), disabled: button.disabled })),
      count: bar.querySelector(".design-result-flip-count")?.textContent ?? null,
      note: bar.querySelector(".design-result-bar-note")?.textContent ?? null,
      inside: rect.left >= 0 && rect.top >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight,
    };
  })()`);

/** Clicks the enabled bar button whose text or accessible name is `label`. */
async function clickBar(window, label) {
  await window.waitUntil(`${label} on the result bar`, () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${BAR} button`)})].find((candidate) => (candidate.textContent.trim() || candidate.getAttribute("aria-label")) === ${JSON.stringify(label)} && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 20_000 });
}

/** The pay button's text in the frame, and whether any element there carries variation markup. */
const shownPay = (window) =>
  inDesign(window, `({ pay: document.getElementById("pay")?.textContent ?? null, pays: document.querySelectorAll("#pay").length, markup: document.querySelector("[data-ps-variant], [data-ps-variants]") !== null })`);

/** Waits for the frame to show alternative `index` alone. */
async function waitForAlternative(window, index) {
  await window.waitUntil(`alternative ${String(index + 1)} in the frame`, async () => {
    const shown = await shownPay(window).catch(() => null);
    return shown !== null && shown.pay === LABELS[index] && shown.pays === 1 && !shown.markup;
  }, { timeout: 20_000 });
}

/**
 * Selects the pay button and sends Variations to your agent with the field empty: the strip's, or
 * with `compact` the compact controls' one click (the request keeps the recipient chosen before).
 */
async function requestVariations(window, { compact = false } = {}) {
  await showPanelList(window);
  await window.waitUntil("#pay in the design", () => inDesign(window, `document.getElementById("pay") !== null`).catch(() => false), { timeout: 20_000 });
  await pickElement(window, "#pay", "the dialog on #pay", async () => (await dialogState(window))?.quote.includes("Button “") ?? false, { request: !compact });
  if (compact) {
    await window.waitUntil("Variations in the compact controls", () =>
      window.evaluate(`(() => {
        const button = [...document.querySelectorAll("${DIALOG} .design-selection-actions button")].find((candidate) => candidate.textContent === "Variations" && !candidate.disabled);
        if (button === undefined) return false;
        button.click();
        return true;
      })()`), { timeout: 20_000 });
    await window.waitUntil("the request to post", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 20_000 });
    return;
  }
  await setRecipient(window, DIALOG, "own_agent");
  const strip = await window.evaluate(`[...document.querySelectorAll("${DIALOG} .design-tool-strip button")].map((button) => button.textContent)`);
  check(strip.includes("Variations"), `The strip offers ${JSON.stringify(strip)}.`);
  await window.waitUntil("Variations in the strip", () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll("${DIALOG} .design-tool-strip button")].find((candidate) => candidate.textContent === "Variations" && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 20_000 });
  await window.waitUntil("the request to post", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 20_000 });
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

/** The specification's discussions, oldest first. */
async function discussions(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  return page.items;
}

const messagesOf = async (window, conversationId) => (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages;

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  const designFile = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, SELECT);
  const read = () => readFileSync(designFile, "utf8");
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Here are three ways to pay.", { requests, workspaceSteps: [{ write: { path: SELECT, contents: VARIED } }] });
  await invoke(window, "save_design_look_again", { preference: { look_again: true } });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // The request asks for three variations; the look-again pass pictures all three.
  await requestVariations(window);
  const looked = await window.waitUntil("the look-again pictures", async () => {
    const discussion = (await discussions(window, specification.id))[0];
    if (discussion === undefined) return null;
    const messages = await messagesOf(window, discussion.id);
    const peerSpec = messages.find((message) => message.author === "PeerSpec");
    return peerSpec === undefined ? null : { discussion, messages, peerSpec };
  }, { timeout: 90_000 });
  const request = looked.messages.find((message) => message.author === "LocalHuman");
  check(request?.body === "Show three variations of this", `The request reads ${JSON.stringify(request?.body)}.`);
  check(looked.peerSpec.attachments.length === 3, `The look-again message has ${String(looked.peerSpec.attachments.length)} pictures (${looked.peerSpec.body}); expected one per alternative.`);

  // SCN-554: the result shows alternative 1 in place with ‹ 1 / 3 ›.
  const first = await window.waitUntil("the variation result's bar", async () => {
    const bar = await shownBar(window);
    return bar?.count === "1 / 3" && bar.buttons.some((button) => button.label === "Keep this") ? bar : null;
  }, { timeout: 90_000 });
  check(first.inside, "The result bar leaves the window.");
  for (const label of ["Previous variation", "Next variation", "Discard", "Try again", "Changes"]) {
    check(first.buttons.some((button) => button.label === label), `The bar offers ${JSON.stringify(first.buttons)}; ${label} is missing.`);
  }
  await waitForAlternative(window, 0);
  check(read() === ORIGINAL, "Showing the variations changed the file.");
  await shotsAtSizes(window, "01-variation-1", () => waitForAlternative(window, 0));

  // › shows alternative 2; ‹ from 1 wraps to 3.
  await clickBar(window, "Next variation");
  await window.waitUntil("2 / 3", async () => (await shownBar(window))?.count === "2 / 3", { timeout: 10_000 });
  await waitForAlternative(window, 1);
  await shotsAtSizes(window, "02-variation-2", () => waitForAlternative(window, 1));
  await clickBar(window, "Previous variation");
  await clickBar(window, "Previous variation");
  await window.waitUntil("3 / 3", async () => (await shownBar(window))?.count === "3 / 3", { timeout: 10_000 });
  await waitForAlternative(window, 2);
  await clickBar(window, "Next variation");
  await clickBar(window, "Next variation");
  await waitForAlternative(window, 1);

  // Keep this on 2 writes only alternative 2 without markup and starts no turn.
  const turnsBefore = turnStarts(requests);
  await clickBar(window, "Keep this");
  const kept = ORIGINAL.replace(PAY, ALTERNATIVES[1]);
  await window.waitUntil("alternative 2 on disk", () => read() === kept, { timeout: 30_000 }).catch((error) => {
    throw new StepFailure(`${error.message} The file reads ${read()}.`);
  });
  check(!read().includes("data-ps-"), "The kept design carries variation markup.");
  await window.waitUntil("the bar to leave", async () => (await shownBar(window)) === null, { timeout: 20_000 });
  await pause(2_000);
  check(turnStarts(requests) === turnsBefore, `Keep this started ${String(turnStarts(requests) - turnsBefore)} agent turns.`);
  await window.screenshot("03-kept");

  // SCN-555: without the markup the result is ordinary and says "No variations found".
  await installFakeProvider(app, "Made it blue instead.", { requests, fileName: "provider-plain", workspaceSteps: [{ write: { path: SELECT, contents: PLAIN } }] });
  await invoke(window, "save_design_look_again", { preference: { look_again: false } });
  await app.restart();
  const restarted = app.window;
  const restored = await restarted
    .waitUntil("the design shown before", () => restarted.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}) !== null && document.body.innerText.includes(${JSON.stringify(SELECT)})`), { timeout: 10_000 })
    .then(() => true, () => false);
  if (!restored) await openDesign(restarted, SELECT);
  await showDiscussionsPanel(restarted);
  await pinDiscussionsPanel(restarted);
  await enterDesignMode(restarted);
  // The kept design's pay button is the request's place now; this time with one click.
  await requestVariations(restarted, { compact: true });
  const plain = await restarted.waitUntil("the ordinary result", async () => {
    const bar = await shownBar(restarted);
    return bar?.note === "No variations found" ? bar : null;
  }, { timeout: 90_000 });
  check(plain.count === null && plain.buttons.some((button) => button.label === "Keep"), `The ordinary result's bar reads ${JSON.stringify(plain)}.`);
  await shotsAtSizes(restarted, "04-no-variations", () => restarted.waitUntil("the note after the resize", async () => (await shownBar(restarted))?.note === "No variations found"));
  await clickBar(restarted, "Discard");
  await restarted.waitUntil("the bar to leave after Discard", async () => (await shownBar(restarted)) === null, { timeout: 20_000 });
  check(read() === kept, "Discard changed the file.");
}
