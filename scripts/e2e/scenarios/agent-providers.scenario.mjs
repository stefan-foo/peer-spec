// Settings > Agent: one section per provider. Turning Claude Code on is saved (and survives
// closing Settings and a restart), turning Codex off is saved too, and the toolbar's icon toggles
// and the composer's buttons are drawn.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  openFixtureDocument,
} from "./fixture-project.mjs";

export const name = "agent-providers";
export const description = "turn providers on and off in Settings, restart, and look at the icon toggles and composer buttons";

const SWITCH = (label) => `button[role=switch][aria-label=${JSON.stringify(label)}]`;
const checked = (window, label) =>
  window.evaluate(`document.querySelector(${JSON.stringify(SWITCH(label))})?.getAttribute("aria-checked") ?? null`);

async function openAgentSettings(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector("dialog.settings-dialog");
  await window.clickByName("Agent", { role: "option" });
  await window.waitForSelector(SWITCH("Use Claude Code"));
  // The switch is disabled until the saved settings are read.
  await window.waitUntil("the provider settings to be read", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SWITCH("Use Claude Code"))}).disabled === false`),
  );
}

async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector("dialog.settings-dialog") === null`));
}

async function expectChecked(window, label, expected) {
  const state = await checked(window, label);
  if (state !== String(expected)) throw new StepFailure(`"${label}" is aria-checked=${state}; expected ${String(expected)}.`);
}

export async function run(app) {
  await addFixtureProject(app);
  let { window } = app;
  await openAgentSettings(window);
  // Both providers are listed the same way.
  for (const provider of ["Codex", "Claude Code"]) {
    await window.waitForSelector(`section.agent-provider[aria-label=${JSON.stringify(provider)}]`);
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
  await openAgentSettings(window);
  await expectChecked(window, "Use Claude Code", true);

  // Codex is optional too.
  await window.click(SWITCH("Use Codex"));
  await window.waitUntil("Codex to show as off", async () => (await checked(window, "Use Codex")) === "false");
  await window.waitUntil("the check to finish", () =>
    window.evaluate(`!document.body.textContent.includes("Checking…")`),
  { timeout: 60_000 });
  await window.screenshot("03-codex-off");
  await closeSettings(window);

  // Both choices survive a restart.
  await app.restart();
  ({ window } = app);
  await window.waitForName(FIXTURE_PROJECT_NAME, { role: "treeitem", timeout: 30_000 });
  await openAgentSettings(window);
  await expectChecked(window, "Use Claude Code", true);
  await expectChecked(window, "Use Codex", false);
  await closeSettings(window);

  // The toolbar's presentation toggles and Home's icon.
  const homeIcon = await window.evaluate(`document.querySelector("button.sidebar-home-row svg.ps-icon") !== null`);
  if (!homeIcon) throw new StepFailure("The Home row draws no icon.");
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] .tree-disclosure`);
  await window.screenshot("03b-before-document");
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const TOGGLE = ".titlebar-content [data-presentation=toggle]";
  const toggle = () =>
    window.evaluate(`(() => { const b = document.querySelector(${JSON.stringify(TOGGLE)}); return { label: b.getAttribute("aria-label"), title: b.title, pressed: b.getAttribute("aria-pressed") }; })()`);
  await window.waitForSelector(TOGGLE);
  let state = await toggle();
  if (JSON.stringify(state) !== JSON.stringify({ label: "Show source", title: "Show source", pressed: "false" })) {
    throw new StepFailure(`The rendered view's toggle is ${JSON.stringify(state)}.`);
  }
  await window.screenshot("04-toolbar-rendered");
  await window.click(TOGGLE);
  await window.waitUntil("the toggle to offer the rendered document", async () => (await toggle()).label === "Show rendered document");
  state = await toggle();
  if (state.pressed !== "true") throw new StepFailure(`The source view's toggle is ${JSON.stringify(state)}.`);
  await window.screenshot("05-toolbar-source");

  // The composer's buttons with a draft.
  await window.click(".titlebar-content .file-strip-discussions");
  await window.waitForSelector(".discussion-start-field");
  await window.click(".discussion-start-field");
  await window.waitForSelector(".discussions-view-thread .composer textarea:focus");
  await window.type("A draft");
  await window.screenshot("06-composer");
}
