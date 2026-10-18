// Settings > Providers (SPEC-021 T7, D2, D3, D9, D10; SCN-399, SCN-400, SCN-401, SCN-407, SCN-410):
// one row per provider with state, version and sign-in method; Claude Code Off, turned on, signs
// in "elsewhere" and shows up in Models without a restart; the copyable `claude auth login`
// command; an API key visible on the row; the details beside the list in a wide window and under
// it at 900 px; protection and the terms info per provider. Light and dark screenshots.

import { copyFileSync, existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";

export const name = "providers-page";
export const description =
  "Settings > Providers lists Codex and Claude Code with state, version and sign-in; turning Claude Code on shows its models on Models without a restart; the sign-in command, an API key on the row, stacked and side-by-side details (900 and 1400 px), protection and terms info; light and dark screenshots (needs fake-codex and fake-claude)";

const VIEW = ".settings-view";
const ROWS = `${VIEW} .provider-layout [role=option]`;
const CODEX_ROW = `${ROWS}:nth-child(1)`;
const CLAUDE_ROW = `${ROWS}:nth-child(2)`;
const CLAUDE_SWITCH = `${VIEW} button[role=switch][aria-label="Use Claude Code"]`;
const DETAILS = `${VIEW} .provider-details`;

/** The fake Claude Code's answer to `claude auth status`. */
const SIGNED_OUT = { loggedIn: false, authMethod: "none" };
const SUBSCRIPTION = { loggedIn: true, authMethod: "claude.ai", subscriptionType: "max" };
const API_KEY = { loggedIn: true, authMethod: "api_key" };

/** Emulates a window of `width` x `height` CSS pixels, or the real window again when `width` is null. */
async function viewport(window, width, height) {
  if (width === null) {
    await window.send("Emulation.clearDeviceMetricsOverride");
    return;
  }
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
  await window.evaluate(`new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))`);
}

const text = (window, selector) =>
  window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? null`);

/** Waits until the text of the element at `selector` contains every part. */
async function waitForParts(window, description, selector, ...parts) {
  await window.waitUntil(description, async () => {
    const shown = await text(window, selector);
    return shown !== null && parts.every((part) => shown.includes(part));
  }, { timeout: 60_000 });
}

/** Writes what the fake Claude Code answers to `claude auth status`. */
function claudeAnswers(app, auth) {
  writeFileSync(join(app.runDirectory, "claude.json"), JSON.stringify({ auth }));
}

/** Installs the fake Claude Code, turned off, and signed out. */
function installFakeClaude(app) {
  const fake = join(process.env.LOCALAPPDATA, "peerspec-target", "debug", "fake-claude.exe");
  if (!existsSync(fake)) throw new StepFailure("Build the repository's fake-claude binary first.");
  const executable = join(app.runDirectory, "claude.exe");
  copyFileSync(fake, executable);
  claudeAnswers(app, SIGNED_OUT);
  return executable;
}

async function openProviders(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(ROWS);
}

async function chooseAppearance(window, appearance) {
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(ROWS);
}

/** SCN-407: the details sit beside the list in a wide window and under it in a narrow one; no horizontal scroll. */
async function checkLayout(window, side) {
  const layout = await window.evaluate(`(() => {
    const list = document.querySelector(${JSON.stringify(`${VIEW} .provider-layout > .ps-list`)}).getBoundingClientRect();
    const details = document.querySelector(${JSON.stringify(DETAILS)}).getBoundingClientRect();
    const scroll = document.querySelector(${JSON.stringify(`${VIEW} .settings-page-scroll`)});
    return {
      beside: details.left >= list.right - 1 && details.top < list.bottom,
      under: details.top >= list.bottom - 1,
      horizontalScroll: scroll.scrollWidth > scroll.clientWidth,
      listWidth: Math.round(list.width),
      detailsWidth: Math.round(details.width),
    };
  })()`);
  if (side && !layout.beside) throw new StepFailure(`The details are not beside the list: ${JSON.stringify(layout)}.`);
  if (!side && !layout.under) throw new StepFailure(`The details are not under the list: ${JSON.stringify(layout)}.`);
  if (layout.horizontalScroll) throw new StepFailure(`The Providers page scrolls horizontally: ${JSON.stringify(layout)}.`);
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await installFakeProvider(app, "{}", {
    usage: {
      footprint: 65_000, window: 272_000,
      fiveHourPercent: 38, fiveHourResetsAt: Math.floor(Date.now() / 1000) + 7_200,
      weeklyPercent: 12, weeklyResetsAt: Math.floor(Date.now() / 1000) + 200_000,
    },
  });
  const claude = installFakeClaude(app);
  await invoke(window, "save_provider_program", { provider: "claude", program: { enabled: false, executable_path: claude } });

  await openProviders(window);
  // The window found no Codex at launch; Check again on the selected provider (Codex) reads the
  // fake and adopts the core's latest setup.
  await window.clickByName("Check again", { role: "button" });

  // SCN-399: Codex ready with its plan, Claude Code off.
  await waitForParts(window, "Codex to read Ready with its plan", CODEX_ROW, "Codex", "Ready", "ChatGPT plan");
  await waitForParts(window, "Claude Code to read Off", CLAUDE_ROW, "Claude Code", "Off");
  if ((await window.evaluate(`document.querySelectorAll(${JSON.stringify(ROWS)}).length`)) !== 2) {
    throw new StepFailure("The Providers list does not show exactly the two providers the core reports.");
  }
  await checkLayout(window, true);
  await window.screenshot("01-providers-wide");

  // Terms info of the selected provider (Codex), as plain text.
  await waitForParts(window, "the Codex terms text", `${DETAILS} .ps-info-description`, "Uses your own Codex sign-in. OpenAI's terms apply.");

  // Turning Claude Code on discovers it without a restart (SCN-399); it is signed out (SCN-400).
  await window.click(CLAUDE_SWITCH);
  await waitForParts(window, "Claude Code to read Not signed in", CLAUDE_ROW, "Not signed in");
  await window.click(CLAUDE_ROW);
  await waitForParts(window, "the Claude Code details", DETAILS, "Claude Code", "Not signed in");
  await waitForParts(window, "the sign-in command", `${DETAILS} .provider-command`, "claude auth login");
  if ((await window.evaluate(`document.querySelector(${JSON.stringify(DETAILS)}).textContent.includes("Open terminal")`))) {
    throw new StepFailure("The Claude Code details offer a terminal launcher.");
  }
  await waitForParts(window, "the Claude Code terms text", `${DETAILS} .ps-info-description`, "Uses your own Claude Code sign-in. Anthropic's terms apply.");
  // SCN-410 (Windows): no command sandbox, and the commands switch says so.
  await waitForParts(window, "the Windows protection text", DETAILS, "No command sandbox on Windows", "Commands run unconfined");
  await waitForParts(window, "the commands row with its tag", DETAILS, "Allow Claude Code to run commands", "Not sandboxed");
  await window.screenshot("02-claude-signed-out");

  // Copy puts the command on the clipboard and says so.
  await window.click(`${DETAILS} .provider-command button`);
  await waitForParts(window, "Copy to confirm", `${DETAILS} .provider-command`, "Copied");

  // The model list follows the provider without a restart (SCN-399).
  await window.clickByName("Models", { role: "option" });
  await window.waitUntil("Claude Code's models in the Models table", () =>
    window.evaluate(`document.querySelector('[aria-label="Models shown in pickers"]')?.textContent.includes("Claude Opus 5.5") === true`),
    { timeout: 60_000 });
  await window.screenshot("03-models-with-claude");
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(ROWS);

  // Signing in elsewhere shows when the window regains focus (SCN-400).
  claudeAnswers(app, SUBSCRIPTION);
  await window.click(CLAUDE_ROW);
  await window.evaluate(`window.dispatchEvent(new Event("focus"))`);
  await waitForParts(window, "Claude Code to read Ready with its subscription", CLAUDE_ROW, "Ready", "Claude subscription");
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${DETAILS} .provider-command`)}) !== null`)) {
    throw new StepFailure("The sign-in command still shows after Claude Code signed in.");
  }

  // An API key is visible on the row (SCN-401), found by Check again.
  claudeAnswers(app, API_KEY);
  await window.clickByName("Check again", { role: "button" });
  await waitForParts(window, "the API key on Claude Code's row", CLAUDE_ROW, "API key");
  await window.screenshot("04-claude-api-key");
  claudeAnswers(app, SUBSCRIPTION);
  await window.clickByName("Check again", { role: "button" });
  await waitForParts(window, "Claude Code back on its subscription", CLAUDE_ROW, "Claude subscription");

  // SCN-407: stacked at 900 px, side by side at 1400 px; light and dark.
  try {
    await viewport(window, 900, 760);
    await checkLayout(window, false);
    await window.screenshot("05-providers-900-light");
    await viewport(window, 1400, 900);
    await checkLayout(window, true);
    await window.screenshot("06-providers-1400-light");
    await chooseAppearance(window, "Dark");
    await checkLayout(window, true);
    await window.screenshot("07-providers-1400-dark");
    await viewport(window, 900, 760);
    await checkLayout(window, false);
    await window.screenshot("08-providers-900-dark");
  } finally {
    await viewport(window, null);
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}
