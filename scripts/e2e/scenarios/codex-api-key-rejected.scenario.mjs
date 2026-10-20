// Settings > Providers, a key Codex refuses: the key sheet stays open with "The key was not saved"
// and the core's message, which quotes neither the key nor Codex's own text (the fake Codex's error
// does quote the key); the field is empty again, Codex stays Not signed in, and Cancel closes the
// sheet. Light and dark screenshots.

import { StepFailure } from "../window.mjs";
import { codexKeyAccount, installFakeProvider } from "./fake-provider.mjs";

export const name = "codex-api-key-rejected";
export const description =
  "Settings > Providers: a key the fake Codex refuses keeps the key sheet open with an error that never quotes the key, an empty field and Codex still Not signed in; Cancel closes it; light and dark screenshots (needs fake-codex)";

const ACCEPTED = "sk-proj-e2e-fixture-accepted-7Qx2";
const REFUSED = "sk-proj-e2e-fixture-refused-9Kp4";
const VIEW = ".settings-view";
const CODEX_ROW = `${VIEW} .provider-layout [role=option]:nth-child(1)`;
const DETAILS = `${VIEW} .provider-details`;
const SHEET = "dialog.provider-key-dialog";
const FIELD = `${SHEET} input`;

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
  await installFakeProvider(app, "A short answer.", { accountRules: codexKeyAccount(app, ACCEPTED) });

  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(CODEX_ROW);
  await window.clickByName("Check again", { role: "button" });
  await waitForParts(window, "Codex to read Not signed in", CODEX_ROW, "Not signed in");

  await window.clickByName("Use API key…", { role: "button" });
  await window.waitForSelector(FIELD);
  await window.type(REFUSED);
  await window.clickByName("Save", { role: "button" });
  await waitForParts(window, "the refusal in the sheet", SHEET, "The key was not saved", "Codex refused the API key");

  const after = await window.evaluate(`(() => {
    const key = ${JSON.stringify(REFUSED)};
    return {
      field: document.querySelector(${JSON.stringify(FIELD)})?.value ?? null,
      inPage: document.documentElement.outerHTML.includes(key),
      codexText: document.documentElement.outerHTML.includes("Invalid API key"),
    };
  })()`);
  if (after.field !== "") throw new StepFailure("The key field still holds the refused key.");
  if (after.inPage) throw new StepFailure("The refused key shows in the page.");
  if (after.codexText) throw new StepFailure("Codex's own error text, which quotes the key, shows in the page.");
  await waitForParts(window, "Codex still Not signed in", CODEX_ROW, "Not signed in");
  await window.screenshot("01-key-refused-light");

  await window.clickByName("Cancel", { role: "button" });
  await window.waitUntil("the key sheet to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SHEET)}) === null`));
  await waitForParts(window, "the sign-in buttons", DETAILS, "Use API key…", "Sign in");

  await window.chooseAppearance("Dark");
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(CODEX_ROW);
  await window.clickByName("Use API key…", { role: "button" });
  await window.waitForSelector(FIELD);
  await window.type(REFUSED);
  await window.clickByName("Save", { role: "button" });
  await waitForParts(window, "the refusal in dark", SHEET, "The key was not saved");
  await window.screenshot("02-key-refused-dark");
  await window.press("Escape");
  await window.waitUntil("the key sheet to close on Escape", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SHEET)}) === null`));
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}
