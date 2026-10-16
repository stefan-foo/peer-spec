// Instructions sent (SPEC-020 T2, REQ-132): Settings > Prompts (the three templates) and the run
// area's "Instructions sent" after one scripted turn (folded, opened, an untrusted entry opened).
// Each state is captured at the default window size and at 900 px.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "agent-instructions";
export const description =
  "Settings > Prompts names the three templates; a scripted turn's run area shows Instructions sent (folded, opened, an untrusted entry opened); screenshots at the default size and at 900 px";

const QUESTION = "Question about instructions";
const VIEW = ".settings-view";

/** Emulates a window of `width` x `height` CSS pixels, or the real window again when `width` is null. */
async function viewport(window, width, height) {
  if (width === null) {
    await window.send("Emulation.clearDeviceMetricsOverride");
    return;
  }
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
}

/** Runs `capture` at the default size, then at 900 px, restoring the window afterwards. */
async function atBothSizes(window, capture) {
  await capture("");
  await viewport(window, 900, 700);
  try {
    await new Promise((resolve) => setTimeout(resolve, 300));
    await capture("-900");
  } finally {
    await viewport(window, null);
  }
}

/** Opens Settings from the navigator footer, as the settings scenarios do. */
async function openSettings(window) {
  await window.focusApplicationPage();
  await window.evaluate(`document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]').focus()`);
  await window.press("Enter");
  await window.waitForSelector(VIEW);
}

/** Opens or closes the folded part of the section or run area whose summary starts with `label`. */
async function setPart(window, scope, label, open) {
  await window.evaluate(`(() => {
    const summary = [...document.querySelectorAll(${JSON.stringify(`${scope} summary`)})].find((entry) => entry.firstChild?.textContent.trim() === ${JSON.stringify(label)} || entry.textContent.trim().startsWith(${JSON.stringify(label)}));
    if (!summary) throw new Error("No part named " + ${JSON.stringify(label)});
    summary.scrollIntoView({ block: "nearest" });
    const details = summary.parentElement;
    if (details.open !== ${JSON.stringify(open)}) summary.click();
  })()`);
  await window.waitUntil(`${label} to be ${open ? "open" : "closed"}`, () =>
    window.evaluate(`(() => {
      const summary = [...document.querySelectorAll(${JSON.stringify(`${scope} summary`)})].find((entry) => entry.textContent.trim().startsWith(${JSON.stringify(label)}));
      return summary?.parentElement.open === ${JSON.stringify(open)};
    })()`),
  { timeout: 10_000 });
}

/** Overflow and cursor facts of the controls under `scope`, printed and asserted. */
async function checkControls(window, scope, description) {
  const facts = await window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(scope)});
    const rect = root.getBoundingClientRect();
    const cut = [...root.querySelectorAll("*")].filter((element) => {
      if (!element.checkVisibility()) return false;
      const box = element.getBoundingClientRect();
      return box.width > 0 && (box.right > rect.right + 1 || box.left < rect.left - 1);
    }).map((element) => element.tagName + "." + element.className);
    const cursors = [...root.querySelectorAll("button, summary")].filter((element) => element.checkVisibility())
      .map((element) => ({ name: (element.textContent.trim() || element.getAttribute("aria-label") || "").slice(0, 30), cursor: getComputedStyle(element).cursor }));
    return { cut, cursors, scrolls: document.documentElement.scrollWidth > window.innerWidth };
  })()`);
  console.log(`    ${description}: cursors ${JSON.stringify([...new Set(facts.cursors.map((entry) => entry.cursor))])}`);
  if (facts.cut.length > 0) throw new StepFailure(`${description}: parts outside their container: ${facts.cut.join(", ")}.`);
  if (facts.scrolls) throw new StepFailure(`${description}: the page scrolls horizontally.`);
  const pointers = facts.cursors.filter((entry) => entry.cursor === "pointer");
  if (pointers.length > 0) console.log(`    ${description}: hand cursor on ${JSON.stringify(pointers)}`);
}

async function checkSettingsPrompts(window) {
  await openSettings(window);
  await window.clickByName("Prompts", { role: "option" });
  await window.waitForSelector(`${VIEW} .settings-code-editor`, { timeout: 30_000 });
  const labels = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${VIEW} [role=tablist] [role=tab], ${VIEW} [role=radiogroup] [role=radio], ${VIEW} .segmented button`)})].map((entry) => entry.textContent.trim())`);
  console.log(`    action labels: ${JSON.stringify(labels)}`);
  for (const expected of ["/ask messages", "Messages to your agent", "Steer"]) {
    if (!(await window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}).innerText.includes(${JSON.stringify(expected)})`))) {
      throw new StepFailure(`The prompts page lacks the label ${JSON.stringify(expected)}.`);
    }
  }
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`04-prompts${suffix}`);
    await checkControls(window, VIEW, `Prompts${suffix}`);
  });
}

async function checkInstructionsSent(window, specificationId) {
  await window.clickByName("Back", { role: "button" });
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const opened = await window.evaluate(`(() => {
    const row = [...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}));
    if (!row) return false;
    row.click(); return true;
  })()`);
  if (!opened) throw new StepFailure(`The discussion about ${specificationId} has no selectable row`);
  const AREA = `${PANEL_THREAD} .agent-run-area`;
  await window.waitForSelector(`${AREA} .agent-work-line summary`, { timeout: 30_000 });
  const summary = await window.evaluate(`document.querySelector(${JSON.stringify(`${AREA} .agent-work-line summary`)}).textContent.trim()`);
  if (!summary.startsWith("Instructions sent")) throw new StepFailure(`The run area's disclosure reads ${JSON.stringify(summary)}.`);
  console.log(`    disclosure: ${JSON.stringify(summary)}`);
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`08-run-input-folded${suffix}`);
    await checkControls(window, PANEL_THREAD, `Run area folded${suffix}`);
  });

  await window.click(`${AREA} .agent-work-line > details > summary`);
  await window.waitUntil("the disclosure to open", () => window.evaluate(`document.querySelector(${JSON.stringify(`${AREA} .agent-work-line > details`)}).open`));
  const parts = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${AREA} .agent-input-parts > details > summary`)})].map((entry) => entry.textContent.trim())`);
  console.log(`    parts: ${JSON.stringify(parts)}`);
  if (!parts[0]?.startsWith("Instructions") || !parts[1]?.startsWith("Prompt")) throw new StepFailure(`The parts read ${JSON.stringify(parts)}.`);
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`09-run-input-open${suffix}`);
    await checkControls(window, PANEL_THREAD, `Run area open${suffix}`);
  });

  // An untrusted entry (the last, the discussion's own comments) is read only when opened.
  const untrusted = parts.at(-1);
  if (untrusted === undefined) throw new StepFailure("The turn's input has no context entry to open.");
  await setPart(window, `${AREA} .agent-input-parts`, untrusted.split(/\s{2,}|(?<=[a-z])(?=\d)/)[0], true);
  await window.waitUntil("the entry's text", () => window.evaluate(`!document.querySelector(${JSON.stringify(AREA)}).innerText.includes("Loading…")`), { timeout: 15_000 });
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`10-run-input-entry-open${suffix}`);
    await checkControls(window, PANEL_THREAD, `Run area entry open${suffix}`);
  });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  await installFakeProvider(app, JSON.stringify({ answer: "Answer for the instructions", proposal: null }));
  const turn = await ask(window, specification.id, QUESTION);
  await window.waitUntil("the answer to arrive", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.body === "Answer for the instructions" && message.author !== "LocalHuman");
  }, { timeout: 60_000 });

  await checkSettingsPrompts(window);
  await checkInstructionsSent(window, specification.id);
}
