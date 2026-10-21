// The composer's options menu lists Approvals (Ask, Auto review, Full access) for the chosen model's
// provider: all three for Codex, with Auto review disabled and explained for OpenCode, which has no
// automatic reviewer. Choosing Full access for OpenCode saves the provider's setting, which Settings >
// Providers > OpenCode then shows, and Codex's stays Ask. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeOpenCode, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "composer-approvals";
export const description =
  "the composer's options menu lists Approvals after Reasoning, with Auto review disabled for OpenCode and enabled for Codex; choosing Full access for OpenCode shows in Settings";

const CHIP = `${PANEL_THREAD} .composer .composer-options .composer-chip`;
const MENU = '.ps-menu[aria-label="Message options"]';
const MODES = ["Ask", "Auto review", "Full access"];

/** The Approvals entries of the open menu: label, checked, disabled, tooltip; plus the order of the section among the menu's entries. */
const approvals = (window) =>
  window.evaluate(`(() => {
    const menu = document.querySelector(${JSON.stringify(MENU)});
    const labels = [...menu.querySelectorAll('[role=menuitemradio], [role=menuitem], [role=heading], .ps-menu-header, .ps-menu-control')].map((entry) => entry.textContent.trim());
    return {
      order: labels,
      entries: ${JSON.stringify(MODES)}.map((mode) => {
        const entry = [...menu.querySelectorAll('[role=menuitemradio]')].find((item) => item.textContent.trim() === mode);
        return entry === undefined ? null : { mode, checked: entry.getAttribute('aria-checked') === 'true', disabled: entry.disabled || entry.getAttribute('aria-disabled') === 'true', title: entry.title };
      }),
    };
  })()`);

async function openMenu(window) {
  await window.click(CHIP);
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

  // Codex: all three modes are available, Ask is the default, after Reasoning and before Refresh models.
  await openMenu(window);
  const codex = await expectApprovals(window, "Ask");
  if (codex.entries.some((entry) => entry.disabled)) throw new StepFailure(`Codex has a disabled approval mode: ${JSON.stringify(codex.entries)}`);
  const at = (label) => codex.order.indexOf(label);
  if (!(at("Reasoning") < at("Approvals") && at("Approvals") < at("Ask") && at("Full access") < at("Refresh models"))) {
    throw new StepFailure(`The menu entries are ordered ${JSON.stringify(codex.order)}; expected Reasoning, Approvals, the modes, then Refresh models.`);
  }
  await menuShots(window, "01-codex-menu");

  // OpenCode: Auto review is disabled with the reason.
  await window.clickByName("Anthropic / Claude Sonnet", { role: "menuitemradio" });
  const opencode = await expectApprovals(window, "Ask");
  const auto = opencode.entries.find((entry) => entry.mode === "Auto review");
  if (!auto.disabled || auto.title !== "OpenCode has no automatic reviewer" || opencode.entries.some((entry) => entry.mode !== "Auto review" && entry.disabled)) {
    throw new StepFailure(`OpenCode's approvals read ${JSON.stringify(opencode.entries)}; expected only Auto review disabled with its reason.`);
  }
  await menuShots(window, "02-opencode-menu");
  await window.clickByName("Full access", { role: "menuitemradio" });
  await expectApprovals(window, "Full access");
  await closeMenu(window);

  // Settings shows the provider's setting: OpenCode Full access, Codex still Ask.
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  const select = 'select[aria-label="Approvals"]';
  for (const [position, provider, expected] of [[3, "OpenCode", "full_access"], [1, "Codex", "ask"]]) {
    await window.waitForSelector(`.settings-view .provider-layout [role=option]:nth-child(${position})`);
    await window.click(`.settings-view .provider-layout [role=option]:nth-child(${position})`);
    await window.waitUntil(`${provider}'s approvals to read ${expected}`, async () => (await window.evaluate(`document.querySelector(${JSON.stringify(select)})?.value`)) === expected);
  }
}
