// Settings > Models: the models table grouped by provider (SPEC-021 T8, D4; REQ-136; SCN-403): one group per provider
// (Codex, then Claude Code) with "n of m shown", a collapse and a group toggle. Collapsing Claude
// Code keeps its models counted as shown; Hide all and Show all save a whole group; hiding all
// Codex models but one keeps that one shown, and the last shown model (its eye and its group's Hide
// all) is refused with a tooltip. The collapse is saved in the presentation preferences (the data
// directory) and survives a restart. A changed provider catalog reaches the Home composer on launch
// while the person's model visibility choices survive. Light and dark screenshots.
// Needs fake-codex and fake-claude.

import { FIXTURE_PROJECT_NAME, addFixtureProject } from "./fixture-project.mjs";
import { StepFailure } from "../window.mjs";
import { installFakeClaude, installFakeProvider } from "./fake-provider.mjs";

export const name = "models-page";
export const description =
  "Settings > Models groups ChatGPT and Claude Code with shown counts, a collapse that survives a restart and Show all / Hide all per group; hiding all ChatGPT models but one keeps one shown and the last shown one is refused with a tooltip; the Home picker reflects added and withdrawn models at launch and keeps deliberate hides; light and dark screenshots (needs fake-codex and fake-claude)";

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

/** Waits for the models table's provider groups. */
async function waitForTable(window) {
  await window.waitForSelector(`${TABLE} .settings-model-group-head`, { timeout: 60_000 });
}

async function openModels(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Models", { role: "option" });
  await waitForTable(window);
}

async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}

async function chooseAppearance(window, appearance) {
  await window.chooseAppearance(appearance);
  await window.clickByName("Models", { role: "option" });
  await waitForTable(window);
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  const setModels = await installFakeProvider(app, "A short answer.", { models: CODEX_MODELS });
  await installFakeClaude(app, { auth: { loggedIn: true, authMethod: "claude.ai", subscriptionType: "max" } });
  // The launch discovers the models of both providers.
  await app.restart();
  await app.window.waitForText("No projects", { timeout: 20_000 });

  await openModels(app.window);
  let { window: page } = app;
  await waitForGroups(page, "ChatGPT and Claude Code with every model shown", [
    { name: "ChatGPT", count: "3 of 3 shown", expanded: "true", toggle: "Hide all" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "true", toggle: "Hide all" },
  ]);
  await page.screenshot("01-both-groups");

  // Collapsing Claude Code hides its rows, not its models: they stay counted as shown.
  await page.clickByName("Claude Code", { role: "button" });
  await waitForGroups(page, "Claude Code collapsed with its count kept", [
    { name: "ChatGPT", expanded: "true" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "false" },
  ]);
  if (await page.evaluate(`document.querySelector(${JSON.stringify(`${TABLE} button[aria-label="Show Opus 5.5"]`)})?.checkVisibility() === true`)) {
    throw new StepFailure("Claude Code's models are still visible after collapsing the group.");
  }
  await page.screenshot("02-claude-collapsed");

  // Hide all Codex models, then show one: it is the only Codex model left, Claude Code keeps three.
  await page.clickByName("Hide all ChatGPT models", { role: "button" });
  await waitForGroups(page, "ChatGPT hidden", [{ name: "ChatGPT", count: "0 of 3 shown", toggle: "Show all" }]);
  await saved(page);
  await page.clickByName("Show Duo", { role: "button" });
  await waitForGroups(page, "Duo shown", [{ name: "ChatGPT", count: "1 of 3 shown" }]);
  await saved(page);

  // Hiding Claude Code too leaves Duo the last shown model: its eye is refused, with the reason.
  await page.clickByName("Hide all Claude Code models", { role: "button" });
  await waitForGroups(page, "Claude Code hidden", [
    { name: "ChatGPT", count: "1 of 3 shown" },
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
  await page.clickByName("Show all ChatGPT models", { role: "button" });
  await waitForGroups(page, "ChatGPT shown again", [{ name: "ChatGPT", count: "3 of 3 shown", toggle: "Hide all", toggleDisabled: true }]);
  await saved(page);
  const hideAll = `${TABLE} button[aria-label="Hide all ChatGPT models"]`;
  const groupTip = await tooltipOf(page, hideAll);
  if (groupTip !== "Keep at least one model shown") throw new StepFailure(`The group toggle's tooltip reads ${JSON.stringify(groupTip)}.`);
  await page.clickByName("Hide all ChatGPT models", { role: "button" });
  await saved(page);
  const after = await groups(page);
  if (after[0].count !== "3 of 3 shown") throw new StepFailure(`The refused Hide all changed ChatGPT: ${JSON.stringify(after)}.`);

  // Dark.
  await chooseAppearance(page, "Dark");
  await page.screenshot("04-models-dark");
  await chooseAppearance(page, "Light");

  // Claude Code's models are shown again before the restart, collapsed as they were.
  await page.clickByName("Show all Claude Code models", { role: "button" });
  await waitForGroups(page, "Claude Code shown again", [
    { name: "ChatGPT" },
    { name: "Claude Code", count: "3 of 3 shown", expanded: "false" },
  ]);
  await saved(page);
  await page.clickByName("Show Mono", { role: "button" });
  await waitForGroups(page, "Mono hidden deliberately", [{ name: "ChatGPT", count: "2 of 3 shown" }]);
  await saved(page);
  await closeSettings(page);
  await addFixtureProject(app);

  // Only the next model/list reply changes. No program change or manual refresh invalidates the catalog.
  setModels([
    ...CODEX_MODELS.filter((model) => model.id !== "duo"),
    { id: "nova", displayName: "Nova", efforts: ["medium"], defaultEffort: "medium" },
  ]);
  await app.restart();
  page = app.window;
  const project = "main.home .home-project-button";
  await page.waitForSelector(project, { timeout: 20_000 });
  if (await page.evaluate(`document.querySelector(${JSON.stringify(project)}).textContent`) !== FIXTURE_PROJECT_NAME) {
    await page.click(project);
    await page.clickByName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  }
  const chip = "main.home .home-start-composer .composer-options .composer-chip";
  const menu = '.ps-menu[aria-label="Model and reasoning"]';
  await page.waitForSelector(chip, { timeout: 60_000 });
  await page.click(chip);
  await page.waitUntil("the Home model picker to offer Nova and Trio, with Duo withdrawn and Mono hidden", () =>
    page.evaluate(`(() => {
      const models = [...document.querySelectorAll(${JSON.stringify(`${menu} [role=menuitemradio]`)})].map((item) => item.textContent);
      return models.includes("Nova") && models.includes("Trio") && !models.includes("Duo") && !models.includes("Mono");
    })()`), { timeout: 60_000 });
  await page.clickByName("Nova", { role: "menuitemradio" });
  await page.waitForSelector(`${menu} [role=menuitemradio][aria-checked=true]`);
  await page.waitUntil("the newly discovered model to be selected", () =>
    page.evaluate(`document.querySelector(${JSON.stringify(`${menu} [role=menuitemradio][aria-checked=true]`)})?.textContent === "Nova"`));
  await page.press("Escape");
  await page.waitUntil("the model picker to close", () =>
    page.evaluate(`document.querySelector(${JSON.stringify(menu)}) === null`));

  await openModels(page);
  await waitForGroups(page, "ChatGPT visibility and Claude Code collapse retained after restart", [
    { name: "ChatGPT", count: "2 of 3 shown", expanded: "true" },
    { name: "Claude Code", expanded: "false" },
  ]);
  const eyes = await page.evaluate(`Object.fromEntries([...document.querySelectorAll(
    '${TABLE} [aria-label="ChatGPT models"] .settings-model-eye'
  )].map((eye) => [eye.getAttribute("aria-label"), eye.getAttribute("aria-pressed")]))`);
  if (eyes["Show Nova"] !== "true" || eyes["Show Mono"] !== "false" || "Show Duo" in eyes) {
    throw new StepFailure(`Unexpected ChatGPT model visibility after restart: ${JSON.stringify(eyes)}.`);
  }
  await page.screenshot("05-collapsed-after-restart");
  await closeSettings(page);
}
