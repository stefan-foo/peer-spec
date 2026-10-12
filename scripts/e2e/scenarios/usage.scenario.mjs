// The context meter and the account limits (SPEC-012 Increment 1 UI, SPEC-015 REQ-095): after a
// turn of the scripted fake Codex reports its token usage, the discussion's composer shows a pie of
// the used share; rendering alone refreshes no limits; opening its popover shows tokens of the
// window, the model and report time, a disabled Compact now with its tooltip, and the account
// limits read from the fake (5-hour and weekly shares, resets); Refresh limits reads again; and
// Settings > Agent lists the same limits for the turned-on provider.

import { randomUUID } from "node:crypto";
import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setMessageMode,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "usage";
export const description =
  "after a scripted turn reports token usage, the composer's pie reads 24%; opening the popover shows 65k of 272k tokens, a disabled Compact now with a tooltip and the 5-hour and weekly limits; Refresh limits reads again; Settings > Agent lists the same limits";

const QUESTION = "Question about usage";
const POPOVER = ".usage-popover";

/** Starts one Ask in the specification through the core, as the composer would. */
async function ask(window, specificationId, body) {
  let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, mode: "ask" } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, mode: "Ask", target_run: null,
    choice: { model: { provider: "Codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null },
    refinement_id: null } });
}

/** The popover's text, its Compact now button and its Refresh limits button, read in the page. */
const popoverFacts = (window) =>
  window.evaluate(`(() => {
    const popover = document.querySelector(${JSON.stringify(POPOVER)});
    if (popover === null) return null;
    const compact = [...popover.querySelectorAll("button")].find((button) => button.textContent === "Compact now");
    const refresh = popover.querySelector('button[aria-label^="Refresh limits"], button[aria-label="Refreshing limits"]');
    return {
      text: popover.innerText,
      compactDisabled: compact?.disabled ?? null,
      compactTitle: compact?.title ?? null,
      refreshLabel: refresh?.getAttribute("aria-label") ?? null,
      refreshDisabled: refresh?.disabled ?? null,
    };
  })()`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  const soon = Math.floor(Date.now() / 1000);
  await installFakeProvider(app, JSON.stringify({ answer: "Answer with usage", proposal: null }), {
    usage: {
      footprint: 65_000,
      window: 272_000,
      fiveHourPercent: 34,
      fiveHourResetsAt: soon + 3 * 3600,
      weeklyPercent: 61,
      weeklyResetsAt: soon + 3 * 86_400,
    },
  });

  const turn = await ask(window, specification.id, QUESTION);
  await window.waitUntil("the answer to arrive", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.id === turn.submission_id && message.body === "Answer with usage" && message.author !== "LocalHuman");
  }, { timeout: 60_000 });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const opened = await window.evaluate(`(() => {
    const row = [...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}));
    if (!row) return false;
    row.click(); return true;
  })()`);
  if (!opened) throw new StepFailure("The asking discussion has no selectable row");
  await window.waitForSelector(`${PANEL_THREAD} .composer textarea`);
  await setMessageMode(window, PANEL_THREAD, "ask");

  // The pie: 65k of 272k tokens is 24%, drawn from the stored report.
  const PIE = `${PANEL_THREAD} .composer button.usage-meter-button`;
  await window.waitUntil("the pie to read 24 percent", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PIE)})?.getAttribute("aria-label") === "Context 24 percent used"`),
  { timeout: 30_000 });
  const pie = await window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(PIE)});
    const chip = button.closest(".composer-controls").querySelector(".composer-chip");
    const pieRect = button.getBoundingClientRect(), chipRect = chip.getBoundingClientRect();
    return { title: button.title, before: pieRect.right <= chipRect.left + 1, sameRow: Math.abs((pieRect.top + pieRect.bottom) / 2 - (chipRect.top + chipRect.bottom) / 2) < 6 };
  })()`);
  if (!pie.title.includes("65k of 272k tokens")) throw new StepFailure(`The pie's tooltip reads ${JSON.stringify(pie.title)}.`);
  if (!pie.before || !pie.sameRow) throw new StepFailure(`The pie is not beside the model chip: ${JSON.stringify(pie)}.`);

  // Rendering alone refreshed nothing: the core holds no limits until a usage view opens.
  const unread = await invoke(window, "provider_limits", { provider: "Codex" });
  if (unread.state !== "Unread") throw new StepFailure(`Limits were read without opening a usage view: ${JSON.stringify(unread.state)}.`);
  await window.screenshot("01-composer-pie");

  // Opening the popover refreshes once and shows the numbers.
  await window.click(PIE);
  await window.waitForSelector(POPOVER);
  await window.waitUntil("the account limits to load", async () => (await popoverFacts(window))?.text.includes("34%") === true, { timeout: 30_000 });
  const facts = await popoverFacts(window);
  for (const expected of ["24%", "65k of 272k tokens", "fixture · reported", "5-hour", "34%", "Weekly", "61%", "Resets in"]) {
    if (!facts.text.includes(expected)) throw new StepFailure(`The popover lacks ${JSON.stringify(expected)}: ${JSON.stringify(facts.text)}.`);
  }
  if (facts.compactDisabled !== true || facts.compactTitle !== "Not available yet") {
    throw new StepFailure(`Compact now is not disabled with its tooltip: ${JSON.stringify(facts)}.`);
  }
  if (facts.refreshLabel !== "Refresh limits" || facts.refreshDisabled !== false) {
    throw new StepFailure(`Refresh limits is not offered: ${JSON.stringify(facts)}.`);
  }
  const read = await invoke(window, "provider_limits", { provider: "Codex" });
  if (typeof read.state !== "object" || !("Read" in read.state)) throw new StepFailure("Opening the popover did not read the limits.");
  await window.screenshot("02-popover");
  // The same card in the light appearance (the theme attribute the toolbar scenario also sets).
  const theme = await window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);
  await window.evaluate(`document.documentElement.dataset.theme = "light"`);
  await window.screenshot("02b-popover-light");
  await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);

  // The explicit Refresh reads again and leaves the numbers in place.
  await window.click(`${POPOVER} button[aria-label="Refresh limits"]`);
  await window.waitUntil("Refresh limits to settle", async () => (await popoverFacts(window))?.refreshLabel === "Refresh limits");
  if (!(await popoverFacts(window)).text.includes("34%")) throw new StepFailure("Refresh limits lost the numbers.");

  // Escape closes the popover and returns the focus to the pie.
  await window.press("Escape");
  await window.waitUntil("the popover to close", () => window.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) === null`));
  if (!(await window.evaluate(`document.activeElement === document.querySelector(${JSON.stringify(PIE)})`))) {
    throw new StepFailure("Closing the popover did not return focus to the pie.");
  }

  // Settings > Agent lists the same limits.
  await window.focusApplicationPage();
  await window.evaluate(`document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]').focus()`);
  await window.press("Enter");
  await window.waitForSelector(".settings-view");
  await window.clickByName("Agent", { role: "option" });
  await window.waitUntil("the usage limits section", () =>
    window.evaluate(`[...document.querySelectorAll(".settings-view .settings-section-header h3")].some((heading) => heading.textContent === "Usage limits")`),
  { timeout: 30_000 });
  await window.waitUntil("the Codex limits", () =>
    window.evaluate(`(() => {
      const section = [...document.querySelectorAll(".settings-view .settings-section")].find((entry) => entry.querySelector("h3")?.textContent === "Usage limits");
      return section?.innerText.includes("5-hour") && section.innerText.includes("34%") && section.innerText.includes("Weekly");
    })()`),
  { timeout: 30_000 });
  await window.evaluate(`[...document.querySelectorAll(".settings-view .settings-section")].find((entry) => entry.querySelector("h3")?.textContent === "Usage limits").scrollIntoView({ block: "start" })`);
  await window.screenshot("03-settings-limits");
}
