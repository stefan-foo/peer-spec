// SPEC-026 D9 (SCN-423, REQ-151.3) on the real window (Windows has no command sandbox): a fresh
// install has Claude Code commands off, so a Claude Code discussion's composer shows no "Not
// sandboxed" tag; with commands turned on the tag stands beside the model chip with its tooltip.
// Needs fake-claude.exe.

import { StepFailure } from "../window.mjs";
import { CLAUDE_CHOICE, ask, installFakeClaude, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "claude-commands-tag";
export const description =
  "with Claude Code commands off (the default on Windows) its composer has no Not sandboxed tag; with them on the tag stands beside the model chip with its tooltip; light, dark and 420 px";

const QUESTION = "What does the style guide say about retries?";
const COMPOSER = `${PANEL_THREAD} .composer`;
const TAG = `${COMPOSER} .composer-tag`;

const tag = (window) =>
  window.evaluate(`(() => { const tag = document.querySelector(${JSON.stringify(TAG)}); return tag === null ? null : { text: tag.textContent, title: tag.title }; })()`);

export async function run(app) {
  await addFixtureProject(app);
  // The launch discovers Codex too; a fake keeps the real program out of the run.
  await installFakeProvider(app, "A short answer.");
  await installFakeClaude(app, { output: "The guide recommends backoff." });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION, CLAUDE_CHOICE);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "The guide recommends backoff.");

  // The composer sends with Claude Code, as a person chooses it in the model menu.
  const chip = `${COMPOSER} .composer-options .composer-chip`;
  await window.waitForSelector(chip, { timeout: 30_000 });
  await window.click(chip);
  await window.clickByName("Opus 5.5", { role: "menuitemradio" });
  await window.press("Escape");

  // A fresh install: commands are off, so the composer says nothing.
  const commands = await invoke(window, "claude_code_commands");
  if (commands.enabled !== false || commands.sandboxed !== false) throw new StepFailure(`A fresh install reads ${JSON.stringify(commands)}; expected commands off and no sandbox (Windows).`);
  await window.waitForSelector(`${COMPOSER} .composer-options`, { timeout: 30_000 });
  if ((await tag(window)) !== null) throw new StepFailure("The composer shows Not sandboxed with commands off.");

  // Commands on, as the person turns them on in Settings > Providers: the tag appears beside the chip.
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  await window.click(".settings-view .provider-layout [role=option]:nth-child(2)");
  const switchSelector = '[role="switch"][aria-label="Allow Claude Code to run commands"]';
  await window.waitUntil("the commands switch to show its saved value", async () => (await window.evaluate(`document.querySelector(${JSON.stringify(switchSelector)})?.getAttribute("aria-checked")`)) === "false");
  await window.click(switchSelector);
  await window.waitUntil("the commands switch to be on and saved", async () => window.evaluate(`(() => { const control = document.querySelector(${JSON.stringify(switchSelector)}); return control.getAttribute("aria-checked") === "true" && !control.disabled; })()`));
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
  await window.waitUntil("the Not sandboxed tag", async () => (await tag(window)) !== null, { timeout: 30_000 });
  const shown = await tag(window);
  if (shown.text !== "Not sandboxed" || !shown.title.includes("without a sandbox") || !shown.title.includes("Settings > Providers")) {
    throw new StepFailure(`The tag reads ${JSON.stringify(shown)}.`);
  }
  await window.setAppearance("Light");
  await window.screenshot("01-tag-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-tag-dark");
  await window.setAppearance("Light");
  await window.emulateViewport(420);
  const fits = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(COMPOSER)}).getBoundingClientRect();
    const tag = document.querySelector(${JSON.stringify(TAG)}).getBoundingClientRect();
    return tag.right <= composer.right + 1 && tag.left >= composer.left - 1;
  })()`);
  if (!fits) throw new StepFailure("The tag leaves the composer at 420 px.");
  await window.screenshot("03-tag-narrow");
  await window.emulateViewport(1200);
}
