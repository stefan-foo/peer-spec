// SPEC-026 D14 (SCN-430, REQ-154) on the real window: after a fake-Codex turn the discussion's
// composer warns before Send. Another Codex model shows the cache warning, a reasoning-level change
// shows nothing, and Claude Code shows the new-session warning with both provider names. Sending
// opens a Claude Code context (the turn is no longer refused) and the fake Claude Code's reply
// arrives. Needs fake-codex.exe and fake-claude.exe.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, installFakeClaude, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, sendMessage, transcriptShows } from "./conversation-steps.mjs";

export const name = "model-switch";
export const description =
  "a discussion composer warns before Send about another Codex model (cache) and another provider (new session), not about a reasoning level; sending to Claude Code opens its context and the reply arrives";

const QUESTION = "Which retry rule is the longest?";
const MODELS = [
  { id: "fixture", displayName: "Fixture", efforts: ["medium", "high"], defaultEffort: "high" },
  { id: "second", displayName: "Second", efforts: ["low", "high"], defaultEffort: "high" },
];
const MODEL_WARNING = "Other model: the next reply re-reads this discussion without the provider's cache, so it uses more of your limits.";
const PROVIDER_WARNING = "Switching to Claude Code starts a new agent session. It reads the whole discussion again and cannot reuse Codex's session, so the first reply uses noticeably more of your limits.";

const COMPOSER = `${PANEL_THREAD} .composer`;
const CHIP = `${COMPOSER} .composer-options .composer-chip`;
const MENU = '.ps-menu[aria-label="Model and reasoning"]';
const WARNING = `${COMPOSER} .ps-notice[data-severity="warning"]`;

/** The composer's warning line, or `null` when it shows none. */
const warning = (window) => window.evaluate(`document.querySelector(${JSON.stringify(`${WARNING} .ps-notice-message`)})?.textContent.trim() ?? null`);

/** Waits until the composer's warning reads `expected` (`null`: none). */
const warningReads = (window, expected) =>
  window.waitUntil(`the composer warning to read ${JSON.stringify(expected)}`, async () => (await warning(window)) === expected, { timeout: 30_000 })
    .catch(async () => { throw new StepFailure(`The composer warning reads ${JSON.stringify(await warning(window))}; expected ${JSON.stringify(expected)}.`); });

/** Opens the model menu, runs `choose` in it and closes it. */
async function inMenu(window, choose) {
  await window.click(CHIP).catch(async (error) => {
    await window.screenshot("99-no-chip");
    throw error;
  });
  await window.waitForSelector(MENU);
  await choose();
  // Choosing a reasoning level closes the menu itself; a model leaves it open.
  if (await window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) !== null`)) await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
}

export async function run(app) {
  await addFixtureProject(app);
  await installFakeProvider(app, "Codex answer.", { models: MODELS });
  const requests = join(app.runDirectory, "claude-requests.jsonl");
  await installFakeClaude(app, { output: "Claude Code answer.", requests });
  // The launch discovers the models of both providers.
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "Codex answer.");
  await window.waitForSelector(CHIP, { timeout: 30_000 });
  await warningReads(window, null);

  // Another reasoning level of the same model: no warning (REQ-154.1).
  await inMenu(window, () => window.clickByName("Medium", { role: "radio" }));
  await warningReads(window, null);

  // Another Codex model: the cache warning.
  await inMenu(window, () => window.clickByName("Second", { role: "menuitemradio" }));
  await warningReads(window, MODEL_WARNING);
  await window.screenshot("01-model-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-model-dark");
  await window.setAppearance("Light");

  // Back to the model the context used: no warning. Then Claude Code: the new-session warning.
  await inMenu(window, () => window.clickByName("Fixture", { role: "menuitemradio" }));
  await warningReads(window, null);
  await inMenu(window, () => window.clickByName("Opus 5.5", { role: "menuitemradio" }));
  await warningReads(window, PROVIDER_WARNING);
  await window.screenshot("03-provider-light");
  await window.emulateViewport(420);
  await window.screenshot("04-provider-narrow");
  const clipped = await window.evaluate(`(() => {
    const notice = document.querySelector(${JSON.stringify(WARNING)});
    return notice.scrollWidth > notice.clientWidth + 1 || notice.getBoundingClientRect().right > window.innerWidth;
  })()`);
  if (clipped) throw new StepFailure("The provider warning is clipped at 420 px.");
  await window.emulateViewport(1200);

  // Sending opens a Claude Code context and its reply arrives; the warning is gone afterwards.
  await sendMessage(window, "And the shortest?");
  await transcriptShows(window, "Claude Code answer.");
  await warningReads(window, null);
  await window.waitUntil("the fake Claude Code to have read the message", async () => readFileSync(requests, "utf8").includes("And the shortest?"), { timeout: 30_000 });
  await window.screenshot("05-after-send");
}
