// SPEC-024 T5.8 (REQ-179.8, REQ-181.1, D37): the strip's More menu. On a selected button More lists Add states, Fill
// with realistic content, Check at other sizes and Link to screen…; the menu and the strip fit inside the
// window light and dark at 1400 and 900 px. Add states sent with the field empty posts "Add the empty, loading and
// error states" and its turn (fake-codex) carries the design request and the action's guide; Fill with realistic
// content sends the field's words after its wording; Check at other sizes names the sizes in its guide. On a single
// design Link to screen… is disabled with "Only on a canvas" (it starts a step on a canvas). Remove takes the
// element out of the file as the person's own change, and its selection dialog and outline close. SCN-556 (Match) is cut (D58). Needs fake-codex.

import { randomUUID } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";
import { DIALOG, DIALOG_FIELD, SELECT, dialogState, enterDesignMode, inDesign, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-actions";
export const description =
  "the strip's More menu: Add states, Fill with realistic content and Check at other sizes send with their wording and guide, Link to screen is disabled off a canvas, Remove; menu fit at 1400 and 900 px";

const STRIP = `${DIALOG} .design-tool-strip`;
const MENU = '[role="menu"][aria-label="More"]';
const MORE_ENTRIES = ["Add states", "Fill with realistic content", "Check at other sizes", "Link to screen…"];

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pause = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

/** Selects `selector` in the design and waits for the dialog on it, with the field focused. */
async function select(window, selector, quote, { request = true } = {}) {
  await showPanelList(window);
  await window.waitUntil(`${selector} in the design`, () => inDesign(window, `document.querySelector(${JSON.stringify(selector)}) !== null`).catch(() => false), { timeout: 20_000 });
  await pickElement(window, selector, `the dialog on ${selector}`, async () => (await dialogState(window))?.quote.includes(quote) ?? false, { request });
  if (request) await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
}

/** Opens the strip's More menu (clicked in the page: the dialog may still be settling after a resize). */
async function openMore(window) {
  await window.waitUntil("More in the strip", () =>
    window.evaluate(`(() => {
      if (document.querySelector(${JSON.stringify(MENU)}) !== null) return true;
      const button = [...document.querySelectorAll(${JSON.stringify(`${STRIP} button`)})].find((candidate) => candidate.textContent === "More" && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return document.querySelector(${JSON.stringify(MENU)}) !== null;
    })()`), { timeout: 10_000 });
}

/** The open More menu's entries, and whether the menu and the strip lie inside the window. */
const moreMenu = (window) =>
  window.evaluate(`(() => {
    const menu = document.querySelector(${JSON.stringify(MENU)});
    const strip = document.querySelector(${JSON.stringify(STRIP)});
    if (menu === null || strip === null) return null;
    const inside = (rect) => rect.left >= -0.5 && rect.top >= -0.5 && rect.right <= innerWidth + 0.5 && rect.bottom <= innerHeight + 0.5;
    const clipped = [...strip.querySelectorAll("button")].filter((button) => button.scrollWidth > button.clientWidth + 1).map((button) => button.textContent);
    return {
      entries: [...menu.querySelectorAll(".ps-menu-item")].map((item) => ({
        label: item.querySelector(".ps-menu-label")?.textContent ?? "",
        disabled: item.disabled,
        title: item.title,
      })),
      menuInside: inside(menu.getBoundingClientRect()),
      stripInside: inside(strip.getBoundingClientRect()),
      clipped,
    };
  })()`);

/** Chooses the enabled More entry `label`. */
async function chooseMore(window, label) {
  await openMore(window);
  await window.waitUntil(`${label} in More`, () =>
    window.evaluate(`(() => {
      const entry = [...document.querySelectorAll(${JSON.stringify(`${MENU} .ps-menu-item`)})].find((item) => item.querySelector(".ps-menu-label")?.textContent === ${JSON.stringify(label)});
      if (entry === undefined || entry.disabled) return false;
      entry.click();
      return true;
    })()`), { timeout: 10_000 });
}

/** The specification's discussions, newest first. */
async function newestDiscussion(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  return page.items[0];
}

const messagesOf = async (window, conversationId) => (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages;

/**
 * Sends More ▸ `label` on `selector` to your agent with `words` in the field, and returns the posted request's
 * body and the turn it started, after the agent answered.
 */
async function sendMore(window, { selector, quote, words, label, specificationId, requests }) {
  const before = turnStarts(requests).length;
  await select(window, selector, quote);
  await setRecipient(window, DIALOG, "own_agent");
  if (words !== "") {
    await window.type(words);
    await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(words)})`));
  }
  await chooseMore(window, label);
  await window.waitUntil("the request to post", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 20_000 });
  await window.waitUntil(`the turn of ${label}`, () => turnStarts(requests).length === before + 1, { timeout: 30_000 });
  const posted = await window.waitUntil(`the agent's answer to ${label}`, async () => {
    const discussion = await newestDiscussion(window, specificationId);
    if (discussion === undefined) return null;
    const messages = await messagesOf(window, discussion.id);
    const request = messages.find((message) => message.author === "LocalHuman");
    return request !== undefined && messages.some((message) => typeof message.author === "object") ? request : null;
  }, { timeout: 60_000 });
  return { body: posted.body, turn: JSON.stringify(turnStarts(requests)[before]) };
}

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  const designFile = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, SELECT);
  const read = () => readFileSync(designFile, "utf8");
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests });
  await invoke(window, "save_design_look_again", { preference: { look_again: false } });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // More lists its actions; on a single design Link to screen is disabled and says why.
  await select(window, "#pay", "Button “Pay”");
  await setRecipient(window, DIALOG, "own_agent");
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await pause(500);
      await openMore(window);
      const menu = await window.waitUntil(`the More menu at ${String(width)} px`, () => moreMenu(window), { timeout: 10_000 });
      check(JSON.stringify(menu.entries.map((entry) => entry.label)) === JSON.stringify(MORE_ENTRIES), `More lists ${JSON.stringify(menu.entries)}.`);
      check(menu.menuInside, `The More menu leaves the window at ${String(width)} px (${appearance}).`);
      check(menu.stripInside, `The strip leaves the window at ${String(width)} px (${appearance}).`);
      check(menu.clipped.length === 0, `The strip clips ${JSON.stringify(menu.clipped)} at ${String(width)} px.`);
      const link = menu.entries.find((entry) => entry.label === "Link to screen…");
      check(link?.disabled === true && link.title === "Only on a canvas", `Link to screen reads ${JSON.stringify(link)} on a single design.`);
      check(menu.entries.filter((entry) => entry.label !== "Link to screen…").every((entry) => !entry.disabled), `Entries are disabled: ${JSON.stringify(menu.entries)}.`);
      await window.screenshot(`01-more-${appearance.toLowerCase()}-${String(width)}`);
      // Closes the menu with its own button.
      await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${STRIP} button`)})].find((candidate) => candidate.textContent === "More")?.click()`);
      await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
    }
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");
  // Esc in the dialog's field closes it (the menu's own button had the focus last).
  await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).focus()`);
  await window.press("Escape");
  await window.waitUntil("the dialog to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));

  // Add states with the field empty: its wording, and the turn carries the request and the action's guide.
  const states = await sendMore(window, { selector: "#pay", quote: "Button “Pay”", words: "", label: "Add states", specificationId: specification.id, requests });
  check(states.body === "Add the empty, loading and error states", `Add states posted ${JSON.stringify(states.body)}.`);
  check(states.turn.includes("peerspec_design_request") && states.turn.includes("AddStates"), "The Add states turn does not carry its request.");
  check(states.turn.includes("#empty, #loading, #error"), "The Add states turn lacks its guide.");
  await window.screenshot("02-add-states");

  // Fill with realistic content sends the field's words after its wording.
  const fill = await sendMore(window, { selector: "#total", quote: "Paragraph", words: "for a grocery order", label: "Fill with realistic content", specificationId: specification.id, requests });
  check(fill.body === "Fill this with realistic content: for a grocery order", `Fill posted ${JSON.stringify(fill.body)}.`);
  check(fill.turn.includes("realistic fixture content"), "The Fill turn lacks its guide.");

  // Check at other sizes names the sizes the agent checks.
  const sizes = await sendMore(window, { selector: "#pay", quote: "Button “Pay”", words: "", label: "Check at other sizes", specificationId: specification.id, requests });
  check(sizes.body === "Check this at other sizes", `Check at other sizes posted ${JSON.stringify(sizes.body)}.`);
  check(sizes.turn.includes("small phone") && sizes.turn.includes("tablet") && sizes.turn.includes("desktop"), "The Check at other sizes turn does not name the sizes.");
  await window.screenshot("03-check-sizes");

  // Remove takes the element out of the file at once, without the agent.
  const turns = turnStarts(requests).length;
  await select(window, "#back", "Button “Back”", { request: false });
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}) === null`), "Remove opened an agent request.");
  await window.clickByName("Remove", { role: "button" });
  await window.waitUntil("#back to leave the file", () => !read().includes('id="back"'), { timeout: 20_000 });
  await window.waitUntil("#back to leave the design", () => inDesign(window, `document.getElementById("back") === null`).catch(() => false), { timeout: 20_000 });
  check(read().includes('id="pay"'), "Remove took more than the element.");
  // The removed element's selection, outline and mark go with it.
  await window
    .waitUntil("the removed element's selection to close", () =>
      window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null && document.querySelector('.design-mark:is([data-kind="selection"], [data-kind="hover"])') === null`), { timeout: 10_000 })
    .catch(async (error) => {
      await window.screenshot("failed-removed-marks");
      const marks = await window.evaluate(`[...document.querySelectorAll(".design-mark")].map((mark) => mark.dataset.kind)`);
      throw new StepFailure(`${error.message} Marks: ${JSON.stringify(marks)}.`);
    });
  await pause(1_000);
  check(turnStarts(requests).length === turns, "Remove started an agent turn.");
  await window.screenshot("04-removed");
}
