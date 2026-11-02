// The reported cost on the real window: two discussions each run one fake Claude Code turn whose
// result reports `total_cost_usd`; the context meter shows the session's cost rounded to cents
// beside the pie, its popover lists this session, this discussion and all Claude Code sessions in
// full, and Settings > Providers > Claude Code shows the provider's total of both sessions. The
// core's `provider_cost` reports the same total and Codex reports none. Needs fake-codex.exe and
// fake-claude.exe.

import { StepFailure } from "../window.mjs";
import { CLAUDE_CHOICE, ask, installFakeClaude, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, openProviderDetails, PANEL_THREAD, setRecipient } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "claude-cost";
export const description =
  "a fake Claude Code turn reporting total_cost_usd shows $0.08 beside the pie, every figure in full in its popover, and the provider's total of two sessions in Settings > Providers";

const FIRST = "What does the first retry rule cost?";
const SECOND = "And the second rule?";
const PIE = `${PANEL_THREAD} .composer button.usage-meter-button`;
const POPOVER = ".usage-popover";

export async function run(app) {
  await addFixtureProject(app);
  // The launch discovers Codex too; a fake keeps the real program out of the run.
  await installFakeProvider(app, "A short answer.");
  await installFakeClaude(app, {
    output: "Claude Code answer with cost.",
    usage: { input_tokens: 1200, cache_read_input_tokens: 30000, cache_creation_input_tokens: 800, output_tokens: 300 },
    result: { total_cost_usd: 0.0824451, modelUsage: { "claude-opus-5-5": { contextWindow: 200000, costUSD: 0.0824451 } } },
  });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, SECOND, CLAUDE_CHOICE);
  await ask(window, specification.id, FIRST, CLAUDE_CHOICE);
  await openDiscussionRow(window, FIRST);
  await transcriptShows(window, "Claude Code answer with cost.");
  await setRecipient(window, PANEL_THREAD, "own_agent");

  // Both sessions reported: the provider's total is exact, Codex reports nothing.
  await window.waitUntil("both sessions' cost to be recorded", async () =>
    (await invoke(window, "provider_cost", { provider: "claude" })).totals[0]?.amount === "0.1648902",
  { timeout: 60_000 });
  const codex = await invoke(window, "provider_cost", { provider: "codex" });
  if (codex.support !== "NotReported" || codex.totals.length !== 0) throw new StepFailure(`Codex reports cost: ${JSON.stringify(codex)}.`);

  // The meter: the pie and the session's cost rounded to cents.
  await window.waitUntil("the meter to show the session cost", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${PIE} .usage-meter-cost`)})?.textContent === "$0.08"`),
  { timeout: 30_000 });
  const meter = await window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(PIE)});
    const pie = button.querySelector(".usage-pie").getBoundingClientRect();
    const cost = button.querySelector(".usage-meter-cost").getBoundingClientRect();
    const box = button.getBoundingClientRect();
    return { title: button.title, label: button.getAttribute("aria-label"), after: cost.left >= pie.right,
      inside: cost.right <= box.right + 0.5 && cost.top >= box.top - 0.5 && cost.bottom <= box.bottom + 0.5 };
  })()`);
  if (!meter.title.includes("session cost $0.08") || !meter.label.includes("session cost $0.08")) {
    throw new StepFailure(`The meter does not name the session cost: ${JSON.stringify(meter)}.`);
  }
  if (!meter.after || !meter.inside) throw new StepFailure(`The cost is not beside the pie inside the button: ${JSON.stringify(meter)}.`);
  await window.screenshot("01-meter-cost");

  // The popover: every figure in full, by the provider's name.
  await window.click(PIE);
  await window.waitForSelector(`${POPOVER} .usage-cost`);
  const text = await window.evaluate(`document.querySelector(${JSON.stringify(`${POPOVER} .usage-cost`)}).innerText`);
  for (const expected of ["Reported cost", "Claude Code", "This session", "$0.0824451", "This discussion", "All Claude Code sessions", "$0.1648902"]) {
    if (!text.includes(expected)) throw new StepFailure(`The cost section lacks ${JSON.stringify(expected)}: ${JSON.stringify(text)}.`);
  }
  if (text.includes("OpenCode")) throw new StepFailure(`The cost section names OpenCode: ${JSON.stringify(text)}.`);
  await window.screenshot("02-popover-cost");
  await window.setAppearance("Dark");
  await window.screenshot("03-popover-cost-dark");
  await window.setAppearance("Light");
  await window.press("Escape");

  // Settings > Providers > Claude Code: the provider's total.
  await window.focusApplicationPage();
  await window.evaluate(`document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]').focus()`);
  await window.press("Enter");
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  await window.waitUntil("the Claude Code row", () =>
    window.evaluate(`[...document.querySelectorAll(".settings-view [role=option]")].some((row) => row.textContent.includes("Claude Code"))`),
  { timeout: 30_000 });
  await window.evaluate(`[...document.querySelectorAll(".settings-view [role=option]")].find((row) => row.textContent.includes("Claude Code")).click()`);
  await openProviderDetails(window);
  await window.waitUntil("the reported cost row", () =>
    window.evaluate(`[...document.querySelectorAll(".settings-view .provider-details .provider-detail-row")].some((row) => row.querySelector(".provider-detail-label")?.textContent === "Cost" && row.innerText.includes("$0.1648902"))`),
  { timeout: 30_000 });
  await window.evaluate(`[...document.querySelectorAll(".settings-view .provider-detail-row")].find((row) => row.querySelector(".provider-detail-label")?.textContent === "Cost").scrollIntoView({ block: "center" })`);
  await window.screenshot("04-settings-cost");
}
