// Instructions sent (SPEC-020 T2/T3, REQ-132): Settings > Prompts (the three templates) and the run
// line's "Instructions sent" button after one scripted turn (closed, opened, an untrusted entry opened);
// a second turn in the same discussion shows its instructions as unchanged (SPEC-026 D4, SCN-419).
// Each state is captured at the default window size and at 900 px.

import { randomUUID } from "node:crypto";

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
  "Settings > Prompts names the three templates; a scripted turn's run line has an Instructions sent button that opens its parts (an untrusted entry opened); the next turn's instructions read as unchanged; screenshots at the default size and at 900 px";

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

const TRANSCRIPT_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const INSTRUCTIONS_BUTTON = ".message-instructions-control";
const DIALOG = "dialog.agent-input-dialog";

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

  // The agent's answer carries the renderer's Instructions sent control in its hover row; the
  // control opens the sheet that names what the agent received.
  const CONTROL = `article.is-agent ${INSTRUCTIONS_BUTTON}`;
  await window.waitUntil("the Instructions sent control in the transcript", () =>
    window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(${JSON.stringify(CONTROL)}) !== null`),
  { timeout: 30_000 });
  const title = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(${JSON.stringify(CONTROL)}).getAttribute("aria-label")`);
  if (title !== "Instructions sent") throw new StepFailure(`The transcript's instructions control is named ${JSON.stringify(title)}.`);
  if (await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`)) {
    throw new StepFailure("The Instructions sent sheet is open before the control was used.");
  }
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`08-run-input-closed${suffix}`);
    await checkControls(window, PANEL_THREAD, `Transcript${suffix}`);
  });

  await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(${JSON.stringify(CONTROL)}).click()`);
  await window.waitForSelector(`${DIALOG} [role=region][aria-label="Instructions sent"]`);
  const SHEET_PARTS = `${DIALOG} .agent-input-parts`;
  const parts = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${SHEET_PARTS} > details > summary`)})].map((entry) => entry.textContent.trim())`);
  console.log(`    parts: ${JSON.stringify(parts)}`);
  // An ordinary turn replies in plain Markdown, so no output format was sent (SPEC-026 D1).
  if (!parts[0]?.startsWith("Instructions") || !parts[1]?.startsWith("Prompt") || parts.some((part) => part.startsWith("Output format"))) {
    throw new StepFailure(`The parts read ${JSON.stringify(parts)}.`);
  }
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`09-run-input-open${suffix}`);
    await checkControls(window, DIALOG, `Instructions sent sheet${suffix}`);
  });

  // A context entry (after the prompt) is read only when opened.
  const entry = parts.slice(2).at(-1);
  if (entry === undefined) throw new StepFailure("The turn's input has no context entry to open.");
  await setPart(window, SHEET_PARTS, entry.split(/s{2,}|(?<=[a-z])(?=d)/)[0], true);
  await window.waitUntil("the entry's text", () => window.evaluate(`!document.querySelector(${JSON.stringify(DIALOG)}).innerText.includes("Loading…")`), { timeout: 15_000 });
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`10-run-input-entry-open${suffix}`);
    await checkControls(window, DIALOG, `Sheet with an entry open${suffix}`);
  });

  await window.press("Escape");
  await window.waitUntil("the sheet to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));

  // The second answer's turn sent no instructions: one line says so, and no Instructions part.
  await window.evaluateInFrame(TRANSCRIPT_FRAME, `[...document.querySelectorAll(${JSON.stringify(CONTROL)})].at(-1).click()`);
  await window.waitForSelector(`${DIALOG} [role=region][aria-label="Instructions sent"]`);
  const unchanged = await window.evaluate(`document.querySelector(${JSON.stringify(`${SHEET_PARTS} > .agent-input-unchanged`)})?.textContent ?? null`);
  const laterParts = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${SHEET_PARTS} > details > summary`)})].map((entry) => entry.textContent.trim())`);
  console.log(`    later parts: ${JSON.stringify(laterParts)}; ${JSON.stringify(unchanged)}`);
  if (unchanged !== "InstructionsUnchanged since an earlier turn" || !laterParts[0]?.startsWith("Prompt")) {
    throw new StepFailure(`The second turn's sheet reads ${JSON.stringify(unchanged)} and ${JSON.stringify(laterParts)}.`);
  }
  await atBothSizes(window, async (suffix) => {
    await window.screenshot(`11-run-input-unchanged${suffix}`);
    await checkControls(window, DIALOG, `Sheet of a later turn${suffix}`);
  });
  await window.press("Escape");
  await window.waitUntil("the sheet to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
}

/** Asks the discussion's own agent `body` again, in the same discussion. */
async function askAgain(window, conversationId, body) {
  let draft = await invoke(window, "start_reply_draft", { conversation_id: conversationId, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: draft.title, body });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "own_agent" }, answer_only: true,
    choice: { model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null },
    refinement_id: null } });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  await installFakeProvider(app, "Answer for the instructions");
  const turn = await ask(window, specification.id, QUESTION);
  const answers = async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.filter((message) => message.body === "Answer for the instructions" && message.author !== "LocalHuman").length;
  };
  await window.waitUntil("the answer to arrive", async () => (await answers()) === 1, { timeout: 60_000 });
  await askAgain(window, turn.conversation_id, "A second question");
  await window.waitUntil("the second answer to arrive", async () => (await answers()) === 2, { timeout: 60_000 });

  await checkSettingsPrompts(window);
  await checkInstructionsSent(window, specification.id);
}
