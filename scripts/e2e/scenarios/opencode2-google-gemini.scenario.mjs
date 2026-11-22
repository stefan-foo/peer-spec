// The real Settings and discussion composer drive a scripted OpenCode 2 server. The fake lists
// the same friendly model name for its gateway and for Google. Only the Google connection may run.
import { execFileSync } from "node:child_process";

import { StepFailure } from "../window.mjs";
import { choose } from "./collaboration-steps.mjs";
import { sendMessage, startDiscussion, transcriptShows } from "./conversation-steps.mjs";
import { installFakeOpenCode2, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, setRecipient, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "opencode2-google-gemini";
export const description = "Copy Google Gemini setup from Settings, distinguish same-name models and send to the direct Google connection through fake OpenCode 2";
export const exclusive = true; // Reads the system clipboard after an explicit Copy action.

const DETAILS = '.provider-details[aria-label="OpenCode details"]';
const MODEL = "gemini-2.5-flash";
const FRIENDLY = "Gemini 2.5 Flash";
const ANSWER = "Google connection fixture answered.";

// Read only an equality result. A failed assertion must never expose other clipboard contents.
function clipboardIs(command) {
  return execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command",
    'if ((Get-Clipboard -Raw) -ceq [Console]::In.ReadToEnd()) { "match" }',
  ], { encoding: "utf8", input: command, windowsHide: true }).trim() === "match";
}

async function copyCommand(window, expected) {
  const field = `${DETAILS} .provider-command`;
  await window.waitUntil("the version-specific command to appear", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${field} code`)})?.textContent === ${JSON.stringify(expected)}`));
  await window.click(`${field} .agent-input-copy button`);
  await window.waitUntil("Copy to write the displayed command", () => clipboardIs(expected));
}

export async function run(app) {
  await addFixtureProject(app);
  for (const provider of ["codex", "claude"]) {
    await invoke(app.window, "save_provider_program", { provider, program: { enabled: false, executable_path: null } });
  }
  const requests = await installFakeOpenCode2(app, {
    models: ["opencode", "google"].map((providerID) => ({ id: MODEL, providerID, name: FRIENDLY, enabled: true, variants: [] })),
    turns: [[{ text: ANSWER }]],
  }, { makeDefault: false });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.clickByName("Providers", { role: "option" });
  // Select the row text, away from its enable/disable switch.
  await window.click('.provider-layout [role=option]:has([aria-label="Use OpenCode"]) b', { timeout: 60_000 });
  await window.waitForSelector(`${DETAILS} select[aria-label="OpenCode model provider"]`);
  await copyCommand(window, "opencode auth login");
  await choose(window, DETAILS, "OpenCode model provider", "google");
  await copyCommand(window, "opencode auth login google");
  await window.waitForText("Google AI Studio");
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${DETAILS} input[type=password]`)}) !== null`)) {
    throw new StepFailure("The OpenCode setup opened a key field inside Peer Spec.");
  }
  await window.screenshot("01-google-setup");

  const catalogReads = () => requests().filter((entry) => entry.method === "GET" && entry.path === "/api/model").length;
  const initialReads = catalogReads();
  await window.clickByName("Check again", { role: "button" });
  await window.waitUntil("Check again to read the OpenCode catalog", () => catalogReads() > initialReads);
  await window.clickByName("Models", { role: "option" });
  for (const backend of ["opencode", "google"]) {
    const row = `[aria-label="OpenCode models"] [title="${backend}/${MODEL}"]`;
    await window.waitUntil(`the Models table to identify the ${backend} connection`, () =>
      window.evaluate(`document.querySelector(${JSON.stringify(row)})?.textContent === ${JSON.stringify(`${backend}/${FRIENDLY}`)}`));
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate('document.querySelector(".settings-view") === null'));

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await startDiscussion(window);
  await setRecipient(window, PANEL_THREAD, "own_agent");
  const chip = `${PANEL_THREAD} .composer-options .composer-chip`;
  await window.click(chip);
  await window.waitForName(`opencode/${FRIENDLY}`, { role: "menuitemradio" });
  await window.clickByName(`google/${FRIENDLY}`, { role: "menuitemradio" });
  await window.press("Escape");
  await window.waitUntil("the composer to select the direct Google connection", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(chip)})?.getAttribute("aria-label")?.includes(${JSON.stringify(`google/${FRIENDLY}`)})`));
  await sendMessage(window, "Summarize the retry rule.");
  await transcriptShows(window, ANSWER);
  const sessions = requests().filter((entry) => entry.method === "POST" && entry.path === "/api/session");
  if (sessions.length !== 1 || sessions[0].body.model?.providerID !== "google" || sessions[0].body.model?.id !== MODEL) {
    throw new StepFailure("The composer did not open exactly one session on the selected Google model.");
  }
  await window.screenshot("02-google-answer");
}
