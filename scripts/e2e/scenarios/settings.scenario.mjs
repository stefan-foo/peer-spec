// Open Settings with Ctrl+, and visit every section.

import { StepFailure } from "../window.mjs";
import { openProviderDetails } from "./fixture-project.mjs";

export const name = "settings";
export const description = "open Settings with Ctrl+, and capture each section";

/** The section titles of Settings, in order (`SettingsView.tsx`). */
const PAGES = ["General", "Providers", "Models", "Agent", "Prompts", "Storage and diagnostics", "About"];

/** The outline style of the navigation list: `none` or `solid`. */
const navigationRing = `getComputedStyle(document.querySelector(".settings-nav .ps-list")).outlineStyle`;

/** The section list: one line per title, the list fills the column below the search field, the ring follows the input device. */
async function checkNavigation(window) {
  const layout = await window.evaluate(`(() => {
    const nav = document.querySelector(".settings-nav");
    const list = nav.querySelector(".ps-list");
    return {
      wrapped: [...nav.querySelectorAll(".settings-nav-title")].filter((title) => title.scrollWidth > title.clientWidth || title.getClientRects()[0].height > 28).map((title) => title.textContent),
      gap: Math.round(nav.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom),
    };
  })()`);
  if (layout.wrapped.length > 0) throw new StepFailure(`Navigation titles wrap or truncate: ${layout.wrapped.join(", ")}`);
  if (layout.gap !== 0) throw new StepFailure(`The section list stops ${layout.gap}px short of the view bottom.`);
  // Ctrl+, focused the list by keyboard: a mouse click must not draw the ring, an arrow key does.
  await window.clickByName("Agent", { role: "option" });
  if ((await window.evaluate(navigationRing)) !== "none") throw new StepFailure("A mouse click drew a focus ring on the navigation.");
  await window.press("ArrowDown");
  if ((await window.evaluate(navigationRing)) !== "solid") throw new StepFailure("The keyboard focus ring is missing on the navigation.");
}

/** SPEC-016, SPEC-021 D2, SPEC-026 D9: "Allow Claude Code to run commands" is in Claude Code's details, off by default without a command sandbox (Windows), tagged Not sandboxed when on, and saves at once. */
async function checkCommandsSwitch(window) {
  await window.waitForSelector(".settings-view .provider-layout [role=option]:nth-child(2)");
  await window.click(".settings-view .provider-layout [role=option]:nth-child(2)");
  await openProviderDetails(window);
  const switchSelector = '[role="switch"][aria-label="Allow Claude Code to run commands"]';
  const checked = () => window.evaluate(`document.querySelector(${JSON.stringify(switchSelector)})?.getAttribute("aria-checked")`);
  await window.waitUntil("the commands switch to be off by default", async () => (await checked()) === "false");
  await window.evaluate(`document.querySelector(${JSON.stringify(switchSelector)}).scrollIntoView({ block: "center" })`);
  // The row shows "off" before the saved value loads, and loading it replaces an earlier click; click
  // again until the saved choice reads on.
  await window.waitUntil("the commands switch to be on", async () => {
    if ((await checked()) === "true") return true;
    if (await window.evaluate(`!document.querySelector(${JSON.stringify(switchSelector)}).disabled`)) await window.click(switchSelector);
    return false;
  });
  await window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(switchSelector)}).disabled`));
  if ((await checked()) !== "true") throw new StepFailure("The commands switch did not stay on after its write.");
  const row = await window.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(switchSelector)}).closest(".settings-row");
    return { tag: row.querySelector(".settings-tag")?.textContent ?? null, label: row.querySelector(".settings-row-label")?.childNodes[0]?.textContent ?? "" };
  })()`);
  if (row.label !== "Allow Claude Code to run commands" || row.tag !== "Not sandboxed") {
    throw new StepFailure(`The commands row reads ${JSON.stringify(row)}; expected the label and the Not sandboxed tag (Windows).`);
  }
  await window.screenshot("02b-agent-commands");
  await window.click(switchSelector);
  await window.waitUntil("the commands switch to be off", async () => (await checked()) === "false");
  // The switch is disabled while its write runs; a click in that time is lost.
  await window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(switchSelector)}).disabled`));
  await window.click(switchSelector);
  await window.waitUntil("the commands switch to be on again", async () => (await checked()) === "true");
}

/** The "Approvals" row in the details of the provider at `position` in the list (1 Codex, 2 Claude Code, 3 OpenCode): Ask by default, the provider's offered modes (the others disabled), an info button, an icon before the mode, and it saves at once. */
async function checkApprovalsPopUp(window, position, provider, offered) {
  await window.click(`.settings-view .provider-layout [role=option]:nth-child(${position})`);
  await openProviderDetails(window);
  const trigger = 'button[aria-label="Approvals"]';
  const menu = '.ps-menu[aria-label="Approvals"]';
  const value = () => window.evaluate(`document.querySelector(${JSON.stringify(trigger)})?.textContent.trim()`);
  const idle = () => window.evaluate(`!document.querySelector(${JSON.stringify(trigger)}).disabled`);
  const choose = async (mode) => {
    await window.click(trigger);
    await window.waitForSelector(menu);
    await window.clickByName(mode, { role: "menuitemradio" });
    await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(menu)}) === null`));
  };
  await window.waitUntil(`${provider}'s approvals to be Ask by default`, async () => (await value()) === "Ask");
  const row = await window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(trigger)});
    const row = button.closest(".settings-row");
    const comboHeight = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--size-combo-height"));
    return { label: row.querySelector(".settings-row-label")?.childNodes[0]?.textContent ?? "", buttons: [...row.querySelectorAll("button")].map((item) => item.getAttribute("aria-label")), previous: row.previousElementSibling?.querySelector(".settings-row-label")?.childNodes[0]?.textContent ?? "", icon: button.querySelector(".approval-mode-icon svg path") !== null, height: button.getBoundingClientRect().height, comboHeight };
  })()`);
  if (row.label !== "Approvals" || row.previous !== "Web access" || !row.buttons.some((label) => /about/i.test(label ?? "")) || !row.icon || row.height !== row.comboHeight) {
    throw new StepFailure(`${provider}'s approvals row reads ${JSON.stringify(row)}; expected the label Approvals right after Web access with an About info button and a pop-up with the mode's icon.`);
  }
  await window.click(trigger);
  await window.waitForSelector(menu);
  const entries = await window.evaluate(`[...document.querySelector(${JSON.stringify(menu)}).querySelectorAll("[role=menuitemradio]")].map((item) => ({ label: item.textContent.trim(), disabled: item.disabled || item.getAttribute("aria-disabled") === "true", icon: item.querySelector(".ps-menu-icon svg path") !== null }))`);
  const enabled = entries.filter((entry) => !entry.disabled).map((entry) => entry.label);
  if (JSON.stringify(enabled) !== JSON.stringify(offered) || entries.length !== 3 || entries.some((entry) => !entry.icon)) {
    throw new StepFailure(`${provider}'s approvals menu reads ${JSON.stringify(entries)}; expected three entries with icons, enabled ${JSON.stringify(offered)}.`);
  }
  await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(menu)}) === null`));
  await window.waitUntil("the write to be possible", idle);
  await choose("Full access");
  await window.waitUntil(`${provider}'s approvals to be Full access`, async () => (await value()) === "Full access");
  await window.waitUntil("the write to finish", idle);
  await choose("Ask");
  await window.waitUntil(`${provider}'s approvals to be Ask again`, async () => (await value()) === "Ask");
  await window.waitUntil("the write to finish", idle);
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await checkNavigation(window);
  for (const [index, page] of PAGES.entries()) {
    await window.clickByName(page, { role: "option" });
    await window.waitUntil(`the Settings header to read ${JSON.stringify(page)}`, () =>
      window.evaluate(`document.querySelector(".settings-header h2")?.textContent === ${JSON.stringify(page)}`),
    );
    if (page === "Models") {
      await window.waitUntil("auxiliary default models to follow Discussions", () =>
        window.evaluate(`["Prompt refiner", "Diagram repair"].every((label) => {
          const model = document.querySelector('select[aria-label="' + label + ' model"]');
          const reasoning = document.querySelector('select[aria-label="' + label + ' reasoning"]');
          return model?.options[0]?.textContent === "Same as Discussions" && model.value === "inherit" && reasoning?.disabled;
        })`),
      );
    }
    if (page === "Providers") {
      await checkCommandsSwitch(window);
      await checkApprovalsPopUp(window, 2, "Claude Code", ["Ask", "Auto review", "Full access"]);
      await checkApprovalsPopUp(window, 1, "Codex", ["Ask", "Auto review", "Full access"]);
      await checkApprovalsPopUp(window, 3, "OpenCode", ["Ask", "Full access"]);
    }
    const slug = page.toLowerCase().replaceAll(" ", "-");
    await window.screenshot(`${String(index + 1).padStart(2, "0")}-${slug}`);
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}
