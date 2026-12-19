// Settings > Providers, Codex signed in with an API key: Use API key… opens the key sheet (masked
// field, Show / Hide, Save disabled while empty); Save passes the key to the fake Codex's own key
// login, the sheet closes and the row and details read "API key" from what Codex reports; Sign out
// asks Codex to remove it. The key never shows in the page after Save. Screenshots never show the
// key in clear text: light, dark and 900 px. A key Codex refuses keeps the sheet open with "The key was
// not saved" and the core's message, which quotes neither the key nor Codex's own text (the fake
// Codex's error does quote the key); the field is empty again, Codex stays Not signed in, and Cancel
// or Escape closes the sheet (light and dark).

import { StepFailure } from "../window.mjs";
import { codexKeyAccount, installFakeProvider, text, waitForParts } from "./fake-provider.mjs";

export const name = "codex-api-key";
export const description =
  "Settings > Providers: ChatGPT's Use API key… sheet (masked, Show / Hide, Save disabled while empty), Save signs ChatGPT in with the key (row and details read API key), Sign out returns to Not signed in; the key never stays in the page; a refused key keeps the sheet open with an error that never quotes the key, an empty field and ChatGPT still Not signed in, and Cancel or Escape closes it; light, dark and 900 px screenshots (needs fake-codex)";

const KEY = "sk-proj-e2e-fixture-accepted-7Qx2";
const REFUSED = "sk-proj-e2e-fixture-refused-9Kp4";
const VIEW = ".settings-view";
const CODEX_ROW = `${VIEW} .provider-layout [role=option]:nth-child(1)`;
const DETAILS = `${VIEW} .provider-details`;
const SHEET = "dialog.provider-key-dialog";
const FIELD = `${SHEET} input`;

/** Fails when the key is anywhere in the page: a field's value, text or an attribute. */
async function expectKeyGone(window, when) {
  const found = await window.evaluate(`(() => {
    const key = ${JSON.stringify(KEY)};
    if (document.documentElement.outerHTML.includes(key)) return "markup";
    return [...document.querySelectorAll("input, textarea")].some((field) => field.value.includes(key)) ? "field" : null;
  })()`);
  if (found !== null) throw new StepFailure(`The API key is still in the page (${found}) ${when}.`);
}

/** Saves the refused key in the open sheet and checks the refusal; the sheet stays open. */
async function saveRefusedKey(window) {
  await window.clickByName("Use API key…", { role: "button" });
  await window.waitForSelector(FIELD);
  await window.type(REFUSED);
  await window.clickByName("Save", { role: "button" });
  await waitForParts(window, "the refusal in the sheet", SHEET, "The key was not saved", "ChatGPT refused the API key");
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
  await waitForParts(window, "ChatGPT still Not signed in", CODEX_ROW, "Not signed in");
}

const sheetClosed = (window) => window.evaluate(`document.querySelector(${JSON.stringify(SHEET)}) === null`);

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await installFakeProvider(app, "A short answer.", { accountRules: codexKeyAccount(app, KEY) });

  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(CODEX_ROW);
  await window.clickByName("Check again", { role: "button" });
  await waitForParts(window, "ChatGPT to read Not signed in", CODEX_ROW, "ChatGPT", "Not signed in");
  await waitForParts(window, "the ChatGPT sign-in buttons", DETAILS, "Use API key…", "Sign in");

  // A refused key: the sheet stays open with the core's message; Cancel closes it.
  await saveRefusedKey(window);
  await window.screenshot("00-key-refused-light");
  await window.clickByName("Cancel", { role: "button" });
  await window.waitUntil("the key sheet to close on Cancel", () => sheetClosed(window));
  await waitForParts(window, "the sign-in buttons after Cancel", DETAILS, "Use API key…", "Sign in");

  await window.clickByName("Use API key…", { role: "button" });
  await window.waitForSelector(FIELD);
  await waitForParts(window, "the key sheet", SHEET, "ChatGPT API key", "OpenAI API key", "Cancel", "Save");
  const empty = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    const save = [...document.querySelectorAll(${JSON.stringify(`${SHEET} button`)})].find((button) => button.textContent.trim() === "Save");
    return { type: field.type, focused: document.activeElement === field, saveDisabled: save.disabled, autocomplete: field.autocomplete };
  })()`);
  if (empty.type !== "password" || !empty.focused || !empty.saveDisabled || empty.autocomplete !== "off") {
    throw new StepFailure(`The empty key sheet is not a focused, masked field with Save disabled: ${JSON.stringify(empty)}.`);
  }
  await window.screenshot("01-key-sheet-empty-light");

  // A paste with surrounding spaces, as copied from a provider's page; the core trims them.
  await window.type(` ${KEY} `);
  await window.click(`${SHEET} button[aria-label="Show key"]`);
  if ((await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).type`)) !== "text") {
    throw new StepFailure("Show key does not reveal the field.");
  }
  await window.click(`${SHEET} button[aria-label="Hide key"]`);
  if ((await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).type`)) !== "password") {
    throw new StepFailure("Hide key does not mask the field again.");
  }
  await window.screenshot("02-key-sheet-masked-light");

  await window.clickByName("Save", { role: "button" });
  await window.waitUntil("the key sheet to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(SHEET)}) === null`), { timeout: 60_000 });
  await waitForParts(window, "ChatGPT's row to read API key", CODEX_ROW, "Ready", "API key");
  await waitForParts(window, "the details to read Signed in · API key", DETAILS, "Signed in · API key", "Sign out");
  await expectKeyGone(window, "after Save");
  await window.screenshot("03-signed-in-with-key-light");

  try {
    await window.chooseAppearance("Dark");
    await window.clickByName("Providers", { role: "option" });
    await waitForParts(window, "the details in dark", DETAILS, "Signed in · API key");
    await window.screenshot("04-signed-in-with-key-dark");
    await window.emulateViewport(900, 760);
    await waitForParts(window, "the details at 900 px", DETAILS, "Signed in · API key");
    const clipped = await window.truncatedTexts(`${DETAILS} .provider-detail-row`);
    if (clipped.length > 0) throw new StepFailure(`Sign-in texts are cut at 900 px: ${JSON.stringify(clipped)}.`);
    await window.screenshot("05-signed-in-with-key-900-dark");
  } finally {
    await window.emulateViewport(null);
  }

  await window.clickByName("Sign out", { role: "button" });
  await waitForParts(window, "ChatGPT to read Not signed in again", CODEX_ROW, "Not signed in");
  await waitForParts(window, "the sign-in buttons again", DETAILS, "Use API key…", "Sign in");
  await window.screenshot("06-signed-out-dark");

  // The refusal in dark; Escape closes the sheet first, then Settings.
  await saveRefusedKey(window);
  await window.screenshot("07-key-refused-dark");
  await window.press("Escape");
  await window.waitUntil("the key sheet to close on Escape", () => sheetClosed(window));
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}
