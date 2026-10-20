// Settings > Providers, Claude Code with an API key: signed out, its details offer Use API key…,
// whose sheet shows Claude Code's own Console login command with Copy and no key field (Claude Code
// creates and keeps the key; Peer Spec never sees it); once the fake Claude Code reports an API key
// sign-in, the row and details read "API key" and no sign-in command or button remains. Light and
// dark screenshots.

import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { codexKeyAccount, installFakeClaude, installFakeProvider } from "./fake-provider.mjs";

export const name = "claude-api-key";
export const description =
  "Settings > Providers: Claude Code's Use API key… sheet shows `claude auth login --console` with Copy and no key field; an API key sign-in the fake Claude Code reports reads Signed in · API key; light and dark screenshots (needs fake-codex and fake-claude)";

const VIEW = ".settings-view";
const CLAUDE_ROW = `${VIEW} .provider-layout [role=option]:nth-child(2)`;
const DETAILS = `${VIEW} .provider-details`;
const SHEET = "dialog.provider-key-dialog";

const text = (window, selector) =>
  window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? null`);

async function waitForParts(window, description, selector, ...parts) {
  await window.waitUntil(description, async () => {
    const shown = await text(window, selector);
    return shown !== null && parts.every((part) => shown.includes(part));
  }, { timeout: 60_000 });
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  // The fake Codex keeps the window's discovery away from any installed Codex.
  await installFakeProvider(app, "A short answer.", { accountRules: codexKeyAccount(app, "sk-unused") });
  await installFakeClaude(app, { auth: { loggedIn: false, authMethod: "none" } }, { enabled: false });

  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(CLAUDE_ROW);
  // Check again on the selected provider (Codex) reads the fake instead of what the launch found.
  await window.clickByName("Check again", { role: "button" });
  await waitForParts(window, "Codex to read the fake", `${VIEW} .provider-layout [role=option]:nth-child(1)`, "Codex", "Not signed in");
  // Turning Claude Code on checks it.
  await window.click(`${VIEW} button[role=switch][aria-label="Use Claude Code"]`);
  await window.click(CLAUDE_ROW);
  await waitForParts(window, "Claude Code to read Not signed in", DETAILS, "Claude Code", "Not signed in", "Use API key…");

  await window.clickByName("Use API key…", { role: "button" });
  await waitForParts(window, "the Console login command", SHEET, "Claude Code API key", "claude auth login --console", "Copy", "Done");
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${SHEET} input`)}) !== null`)) {
    throw new StepFailure("Claude Code's key sheet asks for a key; Claude Code keeps its own.");
  }
  await window.click(`${SHEET} .provider-command button`);
  await waitForParts(window, "Copy to confirm", SHEET, "Copied");
  await window.screenshot("01-claude-console-command-light");
  await window.clickByName("Done", { role: "button" });
  await window.waitUntil("the sheet to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SHEET)}) === null`));

  // Signed in with the Console login elsewhere: the window regaining focus reads it.
  writeFileSync(join(app.runDirectory, "claude.json"), JSON.stringify({ auth: { loggedIn: true, authMethod: "api_key" } }));
  await window.evaluate(`window.dispatchEvent(new Event("focus"))`);
  await waitForParts(window, "Claude Code's row to read API key", CLAUDE_ROW, "Ready", "API key");
  await waitForParts(window, "the details to read Signed in · API key", DETAILS, "Signed in · API key");
  const leftovers = await window.evaluate(`(() => {
    const details = document.querySelector(${JSON.stringify(DETAILS)});
    return {
      command: details.querySelector(".provider-command") !== null,
      useKey: [...details.querySelectorAll("button")].some((button) => button.textContent.includes("Use API key")),
    };
  })()`);
  if (leftovers.command || leftovers.useKey) {
    throw new StepFailure(`A signed-in Claude Code still offers a sign-in: ${JSON.stringify(leftovers)}.`);
  }
  await window.screenshot("02-claude-api-key-light");
  await window.chooseAppearance("Dark");
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(CLAUDE_ROW);
  await window.click(CLAUDE_ROW);
  await waitForParts(window, "the details in dark", DETAILS, "Signed in · API key");
  await window.screenshot("03-claude-api-key-dark");
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}
