// Settings > Providers: one row per provider. Turning Claude Code on is saved (and survives
// closing Settings and a restart), turning Codex off is saved too, and the toolbar's icon toggles
// and the composer's buttons are drawn.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "agent-providers";
export const description = "turn providers on and off in Settings, restart, and look at the icon toggles and composer buttons";

const SWITCH = (label) => `button[role=switch][aria-label=${JSON.stringify(label)}]`;
const checked = (window, label) =>
  window.evaluate(`document.querySelector(${JSON.stringify(SWITCH(label))})?.getAttribute("aria-checked") ?? null`);

async function openProviderSettings(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  // After a restart the launch's provider discovery may still run (it starts the installed CLIs).
  await window.waitForSelector(SWITCH("Use Claude Code"), { timeout: 60_000 });
  // The switch is disabled until the saved settings are read.
  await window.waitUntil("the provider settings to be read", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SWITCH("Use Claude Code"))}).disabled === false`),
  );
}

async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

async function expectChecked(window, label, expected) {
  const state = await checked(window, label);
  if (state !== String(expected)) throw new StepFailure(`"${label}" is aria-checked=${state}; expected ${String(expected)}.`);
}

export async function run(app) {
  await addFixtureProject(app);
  let { window } = app;
  await openProviderSettings(window);
  // Both providers are listed the same way.
  for (const [index, provider] of ["Codex", "Claude Code"].entries()) {
    await window.waitUntil(`the ${provider} row`, () =>
      window.evaluate(`document.querySelector(".provider-layout [role=option]:nth-child(${String(index + 1)})")?.textContent.startsWith(${JSON.stringify(provider)}) === true`),
    );
  }
  await expectChecked(window, "Use Claude Code", false);
  await window.screenshot("01-providers-claude-off");

  // The reported bug: turning Claude Code on was not saved.
  await window.click(SWITCH("Use Claude Code"));
  await window.waitUntil("Claude Code to show as on", async () => (await checked(window, "Use Claude Code")) === "true");
  await window.waitUntil("the check to finish", () =>
    window.evaluate(`!document.body.textContent.includes("Checking…")`),
  { timeout: 60_000 });
  await window.screenshot("02-claude-on");
  await closeSettings(window);
  await openProviderSettings(window);
  await expectChecked(window, "Use Claude Code", true);

  // Codex is optional too.
  await window.click(SWITCH("Use Codex"));
  await window.waitUntil("Codex to show as off", async () => (await checked(window, "Use Codex")) === "false");
  await window.waitUntil("the check to finish", () =>
    window.evaluate(`!document.body.textContent.includes("Checking…")`),
  { timeout: 60_000 });
  await window.screenshot("03-codex-off");
  await closeSettings(window);

  // Both choices survive a restart. Opening Providers starts a sign-in read; quitting while it runs
  // asks the person to confirm ("background operation will be cancelled"), so wait until it settled.
  await window.waitUntil("no background operation to run", async () =>
    (await window.evaluate(`window.__TAURI_INTERNALS__.invoke("prepare_shutdown", {})`)).idle === true,
  );
  await app.restart();
  ({ window } = app);
  await window.waitForName(FIXTURE_PROJECT_NAME, { role: "treeitem", timeout: 30_000 });
  await openProviderSettings(window);
  await expectChecked(window, "Use Claude Code", true);
  await expectChecked(window, "Use Codex", false);
  await closeSettings(window);

  // The document bar's Read | Source control. The Home row leads with a house icon (prototype `ic("home")`).
  const homeIcon = await window.evaluate(`document.querySelector("button.sidebar-home-row svg.ps-icon") !== null`);
  if (!homeIcon) throw new StepFailure("The Home row draws no icon.");
  await window.screenshot("03b-before-document");
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const SOURCE = '.document-bar [role=radio]:nth-child(2)';
  const source = () => window.evaluate(`document.querySelector(${JSON.stringify(SOURCE)}).getAttribute("aria-checked")`);
  await window.waitForSelector(SOURCE);
  if ((await source()) !== "false") throw new StepFailure("The rendered view's Read | Source control checks Source.");
  await window.screenshot("04-toolbar-rendered");
  await window.click(SOURCE);
  await window.waitUntil("Source to be checked", async () => (await source()) === "true");
  await window.screenshot("05-toolbar-source");

  // The composer's buttons with a draft.
  await showDiscussionsPanel(window);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
  await window.type("A draft");
  await window.screenshot("06-composer");
}
