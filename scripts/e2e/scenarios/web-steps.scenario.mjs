// SPEC-026 D6 (SCN-422, REQ-151.2) on the real window: with web access on (the default) a fake
// Claude Code turn offers the web tools, and the discussion's work line lists the search query and
// the fetched address. Turning Web access off for Claude Code in Settings > Providers (the switch
// with its info popover) leaves the next turn's tool list without them. Needs fake-claude.exe.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { CLAUDE_CHOICE, ask, installFakeClaude, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { TRANSCRIPT, fixtureSpecification, openDiscussionRow, sendMessage, transcriptShows } from "./conversation-steps.mjs";

export const name = "web-steps";
export const description =
  "a Claude Code turn with web access on offers WebSearch and WebFetch and its work line lists the query and address; with Web access off in Settings > Providers the next turn offers neither";

const QUESTION = "What does the style guide say about retries?";
const QUERY = "retry backoff guidance";
const URL_FETCHED = "https://example.com/retries";
const SWITCH = '[role="switch"][aria-label="Web access"]';

/** The `--tools` value of each turn the fake Claude Code ran, from its log. */
const toolLists = (log) =>
  readFileSync(log, "utf8").split("\n").filter(Boolean).map((line) => {
    const { argv } = JSON.parse(line);
    return argv[argv.indexOf("--tools") + 1].split(",");
  });

/** Sets Claude Code's Web access in Settings > Providers through its switch, then leaves Settings. */
async function setWebAccess(window, on, screenshot) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(".settings-view .provider-layout [role=option]:nth-child(2)");
  await window.click(".settings-view .provider-layout [role=option]:nth-child(2)");
  await window.waitForSelector(SWITCH);
  const checked = () => window.evaluate(`document.querySelector(${JSON.stringify(SWITCH)})?.getAttribute("aria-checked")`);
  await window.waitUntil("the web switch to show its saved value", async () => (await checked()) === "true", { timeout: 20_000 });
  const row = await window.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(SWITCH)}).closest(".settings-row");
    return { label: row.querySelector(".settings-row-label")?.childNodes[0]?.textContent ?? "", buttons: [...row.querySelectorAll("button")].map((button) => button.getAttribute("aria-label")) };
  })()`);
  if (row.label !== "Web access" || !row.buttons.some((label) => /about/i.test(label ?? ""))) {
    throw new StepFailure(`The web row reads ${JSON.stringify(row)}; expected the label Web access and an About info button.`);
  }
  if (screenshot) await window.screenshot(screenshot);
  if (!on) {
    await window.click(SWITCH);
    await window.waitUntil("the web switch to be off", async () => (await checked()) === "false");
    await window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(SWITCH)}).disabled`));
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

export async function run(app) {
  await addFixtureProject(app);
  const log = join(app.runDirectory, "claude-log.jsonl");
  // The launch discovers Codex too; a fake keeps the real program out of the run.
  await installFakeProvider(app, "A short answer.");
  await installFakeClaude(app, { log, output: "The guide recommends backoff.", web: { query: QUERY, url: URL_FETCHED } });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION, CLAUDE_CHOICE);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "The guide recommends backoff.");

  // On by default: both web tools are offered and the work line lists what the agent searched and fetched.
  const [first] = toolLists(log);
  if (!first.includes("WebSearch") || !first.includes("WebFetch")) throw new StepFailure(`The first turn offered ${first.join(",")}; expected WebSearch and WebFetch.`);
  await window.waitUntil("the work steps to list the query and the address", async () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector('.discussion-work');
    work?.querySelectorAll('details.work-group-details').forEach((group) => { if (!group.open) group.querySelector(':scope > summary').click(); });
    const steps = work?.querySelector(".discussion-work-steps")?.innerText ?? "";
    return steps.includes(${JSON.stringify(QUERY)}) && steps.includes(${JSON.stringify(URL_FETCHED)});
  })()`).catch(() => false), { timeout: 30_000 });
  const steps = await window.evaluateInFrame(TRANSCRIPT, `document.querySelector(".discussion-work .discussion-work-steps").innerText`);
  if (!/Searched the web/.test(steps) || !/Fetched/.test(steps)) throw new StepFailure(`The work steps read ${JSON.stringify(steps)}; expected "Searched the web" and "Fetched".`);
  await window.screenshot("01-web-steps-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-web-steps-dark");
  await window.setAppearance("Light");

  // Off in Settings: the next turn's tools have no web tools.
  await setWebAccess(window, false, "03-web-access-row");
  // The turn is Claude Code's: the composer sends with it once it is chosen in the model menu.
  const chip = `${PANEL_THREAD} .composer .composer-options .composer-chip`;
  await window.click(chip);
  await window.clickByName("Opus 5.5", { role: "menuitemradio" });
  await window.press("Escape");
  await sendMessage(window, "And for timeouts?");
  await window.waitUntil("the second turn to have run", async () => toolLists(log).length === 2, { timeout: 60_000 });
  const second = toolLists(log)[1];
  if (second.some((tool) => tool.startsWith("Web"))) throw new StepFailure(`The turn after turning web access off offered ${second.join(",")}.`);
}
