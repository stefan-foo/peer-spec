// The composer's approvals chip, an icon right after Attach, stands for the approval mode of the
// chosen model's provider (named in its label, Full access tinted, never cut) and opens a menu of Ask, Auto review and
// Full access: all three for Codex, with Auto review disabled and explained for OpenCode, which has no
// automatic reviewer. Choosing Full access for OpenCode saves the provider's setting, which Settings >
// Providers > OpenCode then shows, and Codex's stays Ask. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeOpenCode, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "composer-approvals";
export const description =
  "the composer's approvals chip, an icon after Attach, stands for the mode and opens Ask, Auto review and Full access, with Auto review disabled for OpenCode and enabled for Codex; choosing Full access for OpenCode shows in Settings";

const CHIP = `${PANEL_THREAD} .composer .composer-options .composer-chip`;
const APPROVALS = `${PANEL_THREAD} .composer [data-approvals]`;
const BUTTON = `${APPROVALS} button`;
const MODEL_MENU = '.ps-menu[aria-label="Model and reasoning"]';
const MENU = '.ps-menu[aria-label^="Approvals"]';
const MODES = ["Ask", "Auto review", "Full access"];

/** The entries of the open Approvals menu: label, checked, disabled, tooltip. */
const approvals = (window) =>
  window.evaluate(`(() => {
    const menu = document.querySelector(${JSON.stringify(MENU)});
    return {
      entries: ${JSON.stringify(MODES)}.map((mode) => {
        const entry = [...menu.querySelectorAll('[role=menuitemradio]')].find((item) => item.textContent.trim() === mode);
        return entry === undefined ? null : { mode, checked: entry.getAttribute('aria-checked') === 'true', disabled: entry.disabled || entry.getAttribute('aria-disabled') === 'true', title: entry.title };
      }),
    };
  })()`);

async function openMenu(window) {
  await window.click(BUTTON);
  await window.waitForSelector(MENU);
}

/** Captures the open menu in light and in dark (Settings cannot open over a menu), leaving it open in light. */
async function menuShots(window, name) {
  for (const appearance of ["Dark", "Light"]) {
    await closeMenu(window);
    await window.setAppearance(appearance);
    await openMenu(window);
    await window.screenshot(`${name}-${appearance.toLowerCase()}`);
  }
}

async function closeMenu(window) {
  await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
}

/**
 * Checks the chip is an icon naming `mode` in its label, with Attach right before it and the model
 * chip further on, and that only Full access is tinted apart from the model chip's text.
 */
async function expectChip(window, mode) {
  const chip = await window.evaluate(`(() => {
    const wrapper = document.querySelector(${JSON.stringify(APPROVALS)});
    const button = wrapper.querySelector("button");
    const model = document.querySelector(${JSON.stringify(CHIP)});
    const row = [...wrapper.closest(".composer-controls").querySelectorAll("button")];
    const at = (element) => row.indexOf(element);
    return {
      text: button.textContent.trim(),
      label: button.getAttribute("aria-label"),
      clipped: button.scrollWidth > button.clientWidth,
      tinted: getComputedStyle(button.querySelector(".approval-mode-icon")).color !== getComputedStyle(model).color,
      attachBefore: at(button) - at(document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer button[data-attach]`)})) === 1,
      modelAfter: at(model) > at(button),
    };
  })()`);
  const tinted = mode === "Full access";
  if (chip.text !== "" || chip.label !== `Approvals: ${mode}` || chip.clipped || chip.tinted !== tinted || !chip.attachBefore || !chip.modelAfter) {
    throw new StepFailure(`The approvals chip reads ${JSON.stringify(chip)}; expected an icon labelled ${mode}${tinted ? ", tinted," : ""} after Attach and before the model chip.`);
  }
}

/** Waits until the menu lists the Approvals with `current` checked, and returns them. */
async function expectApprovals(window, current) {
  let last = null;
  await window.waitUntil(`${current} to be the checked approval mode`, async () => {
    last = await approvals(window);
    return last.entries.every((entry) => entry !== null) && last.entries.find((entry) => entry.checked)?.mode === current;
  }, { timeout: 30_000 }).catch(() => { throw new StepFailure(`The Approvals read ${JSON.stringify(last)}; expected ${current} checked.`); });
  return last;
}

export async function run(app) {
  await addFixtureProject(app);
  await installFakeProvider(app, "Codex answer.");
  await installFakeOpenCode(app);
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, "Which provider approvals?");
  await openDiscussionRow(window, "Which provider approvals?");
  await transcriptShows(window, "Codex answer.");
  await window.waitForSelector(CHIP, { timeout: 30_000 });

  // Codex: all three modes are available and Ask is the default, named by the chip.
  await window.waitForSelector(`${APPROVALS}[data-approvals=ask]`, { timeout: 30_000 });
  await expectChip(window, "Ask");
  await openMenu(window);
  const codex = await expectApprovals(window, "Ask");
  if (codex.entries.some((entry) => entry.disabled)) throw new StepFailure(`Codex has a disabled approval mode: ${JSON.stringify(codex.entries)}`);
  await menuShots(window, "01-codex-menu");
  await closeMenu(window);

  // OpenCode: Auto review is disabled with the reason.
  await window.click(CHIP);
  await window.waitForSelector(MODEL_MENU);
  await window.clickByName("Anthropic / Claude Sonnet", { role: "menuitemradio" });
  await window.press("Escape");
  await window.waitUntil("the model menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MODEL_MENU)}) === null`));
  await openMenu(window);
  const opencode = await expectApprovals(window, "Ask");
  const auto = opencode.entries.find((entry) => entry.mode === "Auto review");
  if (!auto.disabled || auto.title !== "OpenCode has no automatic reviewer" || opencode.entries.some((entry) => entry.mode !== "Auto review" && entry.disabled)) {
    throw new StepFailure(`OpenCode's approvals read ${JSON.stringify(opencode.entries)}; expected only Auto review disabled with its reason.`);
  }
  await menuShots(window, "02-opencode-menu");
  await window.clickByName("Full access", { role: "menuitemradio" });
  await window.waitForSelector(`${APPROVALS}[data-approvals=full_access]`, { timeout: 30_000 });
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
  await expectChip(window, "Full access");
  // The chip's icon, which Settings shows again for the same mode.
  const chipIcon = await window.evaluate(`(() => {
    const icon = document.querySelector(${JSON.stringify(BUTTON)}).querySelector(".approval-mode-icon");
    return { path: icon.querySelector("path").getAttribute("d"), color: getComputedStyle(icon).color };
  })()`);
  for (const appearance of ["Dark", "Light"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`03-full-access-chip-${appearance.toLowerCase()}`);
  }

  // Settings shows the provider's setting: OpenCode Full access, Codex still Ask.
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  const trigger = 'button[aria-label="Approvals"]';
  for (const [position, provider, expected] of [[3, "OpenCode", "Full access"], [1, "Codex", "Ask"]]) {
    await window.waitForSelector(`.settings-view .provider-layout [role=option]:nth-child(${position})`);
    await window.click(`.settings-view .provider-layout [role=option]:nth-child(${position})`);
    await window.waitUntil(`${provider}'s approvals to read ${expected}`, async () => (await window.evaluate(`document.querySelector(${JSON.stringify(trigger)})?.textContent.trim()`)) === expected);
    if (expected === "Full access") {
      // The pop-up shows the same icon as the composer chip for the mode, in the same caution tint.
      const icon = await window.evaluate(`(() => {
        const icon = document.querySelector(${JSON.stringify(trigger)}).querySelector(".approval-mode-icon");
        return { path: icon.querySelector("path").getAttribute("d"), color: getComputedStyle(icon).color };
      })()`);
      if (icon.path !== chipIcon.path || icon.color !== chipIcon.color) {
        throw new StepFailure(`Settings shows the Full access icon ${JSON.stringify(icon)}; the composer chip shows ${JSON.stringify(chipIcon)}.`);
      }
    }
  }
  // Opening a provider's details refreshes its limits in the background; quitting while that runs
  // asks the person to confirm ("background operation will be cancelled"), so wait until it settled.
  await window.waitUntil("no background operation to run", async () =>
    (await window.evaluate(`window.__TAURI_INTERNALS__.invoke("prepare_shutdown", {})`)).idle === true,
  );
}
