// SPEC-021 D5 and D6 (REQ-137, SCN-404 to SCN-406) on Home's start composer: the model menu keeps
// its width and height while the selected model changes between one, three and five reasoning
// levels (at a 420 px and a 1400 px wide window), the one-level model shows its level selected and
// quiet, the menu names Codex and Claude Code over their models while both are shown, and hiding
// every Claude Code model removes the headings. Needs fake-codex.exe and fake-claude.exe.
import { copyFileSync, existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject } from "./fixture-project.mjs";

export const name = "model-menu-frame";
export const description =
  "the composer's model menu keeps one width and height across one-, three- and five-level models at 420 and 1400 px, names providers while both are shown, and loses the headings when Claude Code's models are hidden";

const CHIP = "main.home .home-start-composer .composer-chip:not(.composer-to-chip)";
const MENU = '.ps-menu[aria-label="Message options"]';
const LEVELS = `${MENU} .ps-menu-control [role=radio]`;

/** The models the menu is measured with: the fake Codex's one- and three-level models, Claude Code's five-level one. */
const STATES = [
  { model: "Trio", levels: 3 },
  { model: "Mono", levels: 1 },
  { model: "Claude Opus 5.5", levels: 5 },
];

const CODEX_MODELS = [
  { id: "trio", displayName: "Trio", efforts: ["low", "medium", "high"], defaultEffort: "medium" },
  { id: "mono", displayName: "Mono", efforts: ["medium"], defaultEffort: "medium" },
];
const CLAUDE_MODEL_IDS = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

async function setViewport(window, width) {
  await window.send("Emulation.setDeviceMetricsOverride", { width, height: 800, deviceScaleFactor: 1, mobile: false });
  // The layout settles on the new width before anything is measured.
  await window.evaluate("new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
}

async function openMenu(window) {
  await window.waitForSelector(CHIP, { timeout: 60_000 });
  await window.click(CHIP);
  await window.waitForSelector(MENU);
  await window.waitUntil("the menu to be placed", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}).style.left !== ""`));
}

async function closeMenu(window) {
  await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
}

/** The open menu's box, its chip's right edge, its provider headings and its reasoning segments. */
const measure = (window) =>
  window.evaluate(`(() => {
    const menu = document.querySelector(${JSON.stringify(MENU)});
    const box = menu.getBoundingClientRect();
    return {
      left: box.left, top: box.top, width: box.width, height: box.height, right: box.right,
      chipRight: document.querySelector(${JSON.stringify(CHIP)}).getBoundingClientRect().right,
      viewport: window.innerWidth,
      overflows: menu.scrollWidth > menu.clientWidth + 1,
      headings: [...menu.querySelectorAll('li[role=group]')].map((group) => document.getElementById(group.getAttribute('aria-labelledby'))?.textContent),
      segments: [...menu.querySelectorAll('.ps-menu-control [role=radio]')].map((segment) => ({
        text: segment.textContent, checked: segment.getAttribute('aria-checked') === 'true', disabled: segment.disabled,
      })),
    };
  })()`);

/** Chooses `model` in the open menu, which stays open, and waits until its levels are shown. */
async function choose(window, state) {
  await window.clickByName(state.model, { role: "menuitemradio" });
  await window.waitUntil(`${state.model} to show ${String(state.levels)} level(s)`, () =>
    window.evaluate(`(() => {
      const checked = document.querySelector(${JSON.stringify(`${MENU} [role=menuitemradio][aria-checked=true]`)});
      return checked?.textContent === ${JSON.stringify(state.model)}
        && document.querySelectorAll(${JSON.stringify(LEVELS)}).length === ${String(state.levels)};
    })()`),
  );
}

/** Measures the open menu for each state and fails unless its size and edge stay where the first left them. */
async function measureStates(window, label, headings) {
  await openMenu(window);
  let first = null;
  for (const state of STATES) {
    await choose(window, state);
    const box = await measure(window);
    console.log(`    ${label} ${state.model}: ${JSON.stringify({ left: box.left, top: box.top, width: box.width, height: box.height })}`);
    if (JSON.stringify(box.headings) !== JSON.stringify(headings)) {
      throw new StepFailure(`${label}, ${state.model}: provider headings ${JSON.stringify(box.headings)}; expected ${JSON.stringify(headings)}.`);
    }
    if (box.left < 0 || box.right > box.viewport) throw new StepFailure(`${label}, ${state.model}: the menu leaves the window (${JSON.stringify(box)}).`);
    if (box.overflows) throw new StepFailure(`${label}, ${state.model}: the menu is wider than its box (clipped content).`);
    if (state.levels === 1) {
      const [only] = box.segments;
      if (box.segments.length !== 1 || !only.checked || !only.disabled) {
        throw new StepFailure(`${label}: the one-level model should show a single selected, non-interactive segment: ${JSON.stringify(box.segments)}.`);
      }
    }
    // The edge follows the chip (align end) unless the window margin holds the menu back.
    if (box.left > 8 && Math.abs(box.right - box.chipRight) > 1) {
      throw new StepFailure(`${label}, ${state.model}: the menu's right edge (${String(box.right)}) is not its chip's (${String(box.chipRight)}).`);
    }
    if (first === null) {
      first = box;
    } else if (Math.abs(box.width - first.width) > 0.5 || Math.abs(box.height - first.height) > 0.5 || Math.abs(box.top - first.top) > 1) {
      throw new StepFailure(`${label}: the menu changed from ${JSON.stringify({ width: first.width, height: first.height, top: first.top })} to ${JSON.stringify({ width: box.width, height: box.height, top: box.top })} for ${state.model} (SCN-404).`);
    } else if (Math.abs(box.chipRight - first.chipRight) <= 1 && Math.abs(box.left - first.left) > 1) {
      throw new StepFailure(`${label}: the menu's left edge moved from ${String(first.left)} to ${String(box.left)} for ${state.model} (SCN-404).`);
    }
    await window.screenshot(`${label}-${state.model.toLowerCase().replaceAll(" ", "-")}`);
  }
  await closeMenu(window);
}

const theme = (window) => window.evaluate("document.documentElement.dataset.theme ?? 'light'");

async function setTheme(window, appearance) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  await window.waitUntil(`the window theme to be ${appearance}`, async () => (await theme(window)) === appearance.toLowerCase());
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** The menu with the one- and the five-level model selected, in light and in dark, ending in light. */
async function themedShots(window) {
  for (const appearance of ["Light", "Dark"]) {
    if ((await theme(window)) !== appearance.toLowerCase()) await setTheme(window, appearance);
    await openMenu(window);
    for (const state of [STATES[1], STATES[2]]) {
      await choose(window, state);
      await window.screenshot(`themed-${appearance.toLowerCase()}-${state.model.toLowerCase().replaceAll(" ", "-")}`);
    }
    await closeMenu(window);
  }
  await setTheme(window, "Light");
}

export async function run(app) {
  await addFixtureProject(app);
  const fakeClaude = join(process.env.LOCALAPPDATA, "peerspec-target", "debug", "fake-claude.exe");
  if (!existsSync(fakeClaude)) throw new StepFailure("Build the repository's fake-claude binary first.");
  await installFakeProvider(app, "{}", { models: CODEX_MODELS });
  const claude = join(app.runDirectory, "claude.exe");
  copyFileSync(fakeClaude, claude);
  writeFileSync(join(app.runDirectory, "claude.json"), JSON.stringify({ wait_for_interrupt: true }));
  await invoke(app.window, "save_provider_program", { provider: "claude", program: { enabled: true, executable_path: claude } });

  // The launch discovers the models of both providers.
  await app.restart();
  await app.window.waitForSelector("main.home", { timeout: 20_000 });

  // SCN-404 and SCN-406 (headings shown): Codex and Claude Code models share the menu.
  const both = ["Codex", "Claude Code"];
  await setViewport(app.window, 1400);
  await measureStates(app.window, "wide", both);
  await setViewport(app.window, 420);
  await measureStates(app.window, "narrow", both);
  await setViewport(app.window, 1400);
  await themedShots(app.window);

  // SCN-406 (headings gone): every Claude Code model hidden, as Settings > Models does.
  for (const id of CLAUDE_MODEL_IDS) {
    await invoke(app.window, "toggle_model_visibility", { model: { provider: "claude", model_id: id }, effort: null, shown: false });
  }
  await app.restart();
  await app.window.waitForSelector("main.home", { timeout: 20_000 });
  await setViewport(app.window, 1400);
  await openMenu(app.window);
  const plain = await measure(app.window);
  if (plain.headings.length > 0) throw new StepFailure(`Provider headings remain with only Codex models shown: ${JSON.stringify(plain.headings)}.`);
  const names = await app.window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${MENU} [role=menuitemradio]`)})].map((item) => item.textContent)`);
  if (JSON.stringify(names) !== JSON.stringify(["Trio", "Mono"])) throw new StepFailure(`The plain list reads ${JSON.stringify(names)}; expected Trio and Mono.`);
  await app.window.screenshot("one-provider");
  await closeMenu(app.window);
}
