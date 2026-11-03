// Settings > Models > Manage models… grouped by provider (SPEC-021 T8, D4; REQ-136; SCN-403): one group per provider
// (Codex, then Claude Code) with "n of m shown", a collapse and a group toggle. Collapsing Claude
// Code keeps its models counted as shown; Hide all and Show all save a whole group; hiding all
// Codex models but one keeps that one shown, and the last shown model (its eye and its group's Hide
// all) is refused with a tooltip. The collapse is saved in the presentation preferences (the data
// directory) and survives a restart. Light and dark screenshots.
// Needs fake-codex and fake-claude.

import { StepFailure } from "../window.mjs";
import { installFakeClaude, installFakeProvider } from "./fake-provider.mjs";

export const name = "models-page";
export const description =
  "Settings > Models groups Codex and Claude Code with shown counts, a collapse that survives a restart and Show all / Hide all per group; hiding all Codex models but one keeps one shown and the last shown one is refused with a tooltip; light and dark screenshots (needs fake-codex and fake-claude)";

const VIEW = ".settings-view";
const TABLE = `${VIEW} [aria-label="Models shown in pickers"]`;
const TOOLTIP = '[role="tooltip"]';

const CODEX_MODELS = [
  { id: "trio", displayName: "Trio", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
  { id: "mono", displayName: "Mono", efforts: ["medium"], defaultEffort: "medium" },
  { id: "duo", displayName: "Duo", efforts: ["medium", "high"], defaultEffort: "medium" },
];

/** What each group heading says, in page order: the provider, its count and its group toggle. */
const groups = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${TABLE} .settings-model-group-head`)})].map((head) => {
    const toggle = [...head.querySelectorAll("button")].find((button) => /^(Show|Hide) all/.test(button.textContent));
    return {
      name: head.querySelector("h4").textContent,
      count: head.querySelector(".settings-model-group-count").textContent,
      expanded: head.querySelector("button[aria-expanded]")?.getAttribute("aria-expanded") ?? null,
      toggle: toggle?.textContent ?? null,
      toggleDisabled: toggle?.getAttribute("aria-disabled") === "true",
    };
  })`);

async function waitForGroups(window, description, expected) {
  await window.waitUntil(description, async () => {
    const found = await groups(window);
    return expected.every((want, index) => Object.entries(want).every(([key, value]) => found[index]?.[key] === value));
  }, { timeout: 60_000 });
}

/** Waits until no save is running on the page. */
const saved = (window) =>
  window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(`${VIEW} .settings-row-saving`)})`));

/** Moves the real mouse over the element and returns the tooltip it shows. */
async function tooltipOf(window, selector) {
  const box = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  await window.hoverAt(0, 0);
  await window.waitUntil("an earlier tooltip to close", () => window.evaluate(`document.querySelector(${JSON.stringify(TOOLTIP)}) === null`));
  await window.hoverAt(box.x, box.y);
  // The bubble never takes the pointer, so the harness's visible-and-unobscured wait does not apply.
  await window.waitUntil("the tooltip", () => window.evaluate(`document.querySelector(${JSON.stringify(TOOLTIP)}) !== null`));
  return window.evaluate(`document.querySelector(${JSON.stringify(TOOLTIP)}).textContent`);
}

const MANAGE_DIALOG = `${VIEW} dialog.manage-models-dialog`;

/** Opens the Manage models sheet, which holds the table (SPEC-035 A9), and waits for its groups. */
async function openManage(window) {
  await window.clickByName("Manage models…", { role: "button" });
  await window.waitForSelector(`${TABLE} .settings-model-group-head`, { timeout: 60_000 });
}

/** Closes the sheet with Done when it is open. */
async function closeManage(window) {
  if (await window.evaluate(`document.querySelector(${JSON.stringify(MANAGE_DIALOG)}) === null`)) return;
  await window.clickByName("Done", { role: "button" });
  await window.waitUntil("the Manage models sheet to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MANAGE_DIALOG)}) === null`));
}

async function openModels(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Models", { role: "option" });
  await openManage(window);
}

async function closeSettings(window) {
  await closeManage(window);
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}

async function chooseAppearance(window, appearance) {
  await closeManage(window);
  await window.chooseAppearance(appearance);
  await window.clickByName("Models", { role: "option" });
  await openManage(window);
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await installFakeProvider(app, "A short answer.", { models: CODEX_MODELS });
  await installFakeClaude(app, { auth: { loggedIn: true, authMethod: "claude.ai", subscriptionType: "max" } });
  // The launch discovers the models of both providers.
  await app.restart();
  await app.window.waitForText("No projects", { timeout: 20_000 });

  await openModels(app.window);
  let { window: page } = app;
  await waitForGroups(page, "Codex and Claude Code with every model shown", [
    { name: "Codex", count: "3 of 3 shown", expanded: "true", toggle: "Hide all" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "true", toggle: "Hide all" },
  ]);
  await page.screenshot("01-both-groups");

  // Collapsing Claude Code hides its rows, not its models: they stay counted as shown.
  await page.clickByName("Claude Code", { role: "button" });
  await waitForGroups(page, "Claude Code collapsed with its count kept", [
    { name: "Codex", expanded: "true" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "false" },
  ]);
  if (await page.evaluate(`document.querySelector(${JSON.stringify(`${TABLE} button[aria-label="Show Opus 5.5"]`)})?.checkVisibility() === true`)) {
    throw new StepFailure("Claude Code's models are still visible after collapsing the group.");
  }
  await page.screenshot("02-claude-collapsed");

  // Hide all Codex models, then show one: it is the only Codex model left, Claude Code keeps three.
  await page.clickByName("Hide all Codex models", { role: "button" });
  await waitForGroups(page, "Codex hidden", [{ name: "Codex", count: "0 of 3 shown", toggle: "Show all" }]);
  await saved(page);
  await page.clickByName("Show Duo", { role: "button" });
  await waitForGroups(page, "Duo shown", [{ name: "Codex", count: "1 of 3 shown" }]);
  await saved(page);

  // Hiding Claude Code too leaves Duo the last shown model: its eye is refused, with the reason.
  await page.clickByName("Hide all Claude Code models", { role: "button" });
  await waitForGroups(page, "Claude Code hidden", [
    { name: "Codex", count: "1 of 3 shown" },
    { name: "Claude Code", count: "0 of 3 shown", toggle: "Show all", expanded: "false" },
  ]);
  await saved(page);
  const eye = `${TABLE} button[aria-label="Show Duo"]`;
  if ((await page.evaluate(`document.querySelector(${JSON.stringify(eye)}).getAttribute("aria-disabled")`)) !== "true") {
    throw new StepFailure("The last shown model's eye is not disabled.");
  }
  const eyeTip = await tooltipOf(page, eye);
  if (eyeTip !== "Keep at least one model shown") throw new StepFailure(`The last model's tooltip reads ${JSON.stringify(eyeTip)}.`);
  await page.screenshot("03-last-model-refused");

  // With every Codex model shown again, Codex holds all the shown models: its Hide all is refused.
  await page.clickByName("Show all Codex models", { role: "button" });
  await waitForGroups(page, "Codex shown again", [{ name: "Codex", count: "3 of 3 shown", toggle: "Hide all", toggleDisabled: true }]);
  await saved(page);
  const hideAll = `${TABLE} button[aria-label="Hide all Codex models"]`;
  const groupTip = await tooltipOf(page, hideAll);
  if (groupTip !== "Keep at least one model shown") throw new StepFailure(`The group toggle's tooltip reads ${JSON.stringify(groupTip)}.`);
  await page.clickByName("Hide all Codex models", { role: "button" });
  await saved(page);
  const after = await groups(page);
  if (after[0].count !== "3 of 3 shown") throw new StepFailure(`The refused Hide all changed Codex: ${JSON.stringify(after)}.`);

  // Dark.
  await chooseAppearance(page, "Dark");
  await page.screenshot("04-models-dark");
  await chooseAppearance(page, "Light");

  // Claude Code's models are shown again before the restart, collapsed as they were.
  await page.clickByName("Show all Claude Code models", { role: "button" });
  await waitForGroups(page, "Claude Code shown again", [
    { name: "Codex" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "false" },
  ]);
  await saved(page);
  await closeSettings(page);

  // The collapse is the person's: it survives a restart.
  await app.restart();
  page = app.window;
  await page.waitForText("No projects", { timeout: 20_000 });
  await openModels(page);
  await waitForGroups(page, "Claude Code still collapsed after the restart", [
    { name: "Codex", expanded: "true" },
    { name: "Claude Code", expanded: "false" },
  ]);
  await page.screenshot("05-collapsed-after-restart");
  await closeSettings(page);
}
