// A turn the agent's context refuses (SPEC-026 follow-up): the permission settings a turn asks for
// differ from the ones the discussion's session was opened under, so the core refuses the turn. The
// failed work line then offers Start new session instead of Retry (a retry would be refused again),
// with its tooltip; choosing it ends the context and clears the failure, and the discussion's next
// turn is answered by a new session.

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

export const name = "context-refusal";
export const description =
  "a turn refused because the session's permission settings changed fails with Start new session (tooltip) in place of Retry; choosing it clears the failure and the discussion's next turn is answered by a new session; screenshots";

const ANSWER = "Answer in the session";
const QUESTION = "Question before the refusal";
const TRANSCRIPT_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const FAILED = ".discussion-work.is-failed";
const ACTION_BUTTONS = `${FAILED} button.discussion-work-action`;
const CHOICE = { model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null };
/** Integration switches that differ from the saved ones (the fake provider turns them off), so the session's recorded boundary no longer matches. */
const CHANGED_INTEGRATIONS = { mcp_servers_enabled: true, plugins_enabled: true, skills_enabled: true };

/** Asks the discussion's own agent `body` again, in the same discussion, with the given turn choice. */
async function askAgain(window, conversationId, body, choice) {
  let draft = await invoke(window, "start_reply_draft", { conversation_id: conversationId, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: draft.title, body });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "own_agent" }, answer_only: true, choice, refinement_id: null } });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  await installFakeProvider(app, ANSWER);

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  const answers = async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.filter((message) => message.body === ANSWER && message.author !== "LocalHuman").length;
  };
  await window.waitUntil("the first answer to arrive", async () => (await answers()) === 1, { timeout: 60_000 });

  // The second turn asks for other permission settings than the session was opened under.
  const refused = await askAgain(window, turn.conversation_id, "A question under other permissions", { ...CHOICE, integrations: CHANGED_INTEGRATIONS });
  const runId = refused.action.TurnStarted?.run_id ?? refused.action.StartedNewTurn?.run_id;
  if (runId === undefined) throw new StepFailure(`The second question started no turn: ${JSON.stringify(refused.action)}.`);
  await window.waitUntil("the second run to end", async () => ["Failed", "Completed", "Stopped"].includes((await invoke(window, "agent_run", { run_id: runId })).status), { timeout: 60_000 });
  const run = await invoke(window, "agent_run", { run_id: runId });
  if (run.status !== "Failed" || run.context_refused !== true || !/permission settings changed/.test(run.error ?? "")) {
    throw new StepFailure(`The failed run reads ${JSON.stringify({ status: run.status, context_refused: run.context_refused, error: run.error })}.`);
  }

  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.waitUntil("the discussion row", async () => window.evaluate(`!![...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}))`), { timeout: 60_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)})).click()`);
  await window.waitUntil(
    "the failed work line in the transcript",
    async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)}).length > 0`).catch(() => false),
    { timeout: 60_000 },
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("01-refused");
  const shown = await window.evaluateInFrame(TRANSCRIPT_FRAME, `[...document.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)})].map((button) => ({ label: button.textContent.trim(), title: button.title }))`);
  const labels = shown.map((button) => button.label);
  const tooltip = shown.find((button) => button.label === "Start new session")?.title;
  if (JSON.stringify(labels) !== JSON.stringify(["Start new session", "Open settings", "Dismiss"])
    || tooltip !== "Starts a new agent session for this discussion. It reads the whole discussion again.") {
    throw new StepFailure(`The refused turn offers ${JSON.stringify(shown)}.`);
  }

  await window.evaluateInFrame(TRANSCRIPT_FRAME, `[...document.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)})].find((button) => button.textContent.trim() === "Start new session").click()`);
  await window.waitUntil("the failed work line to leave the transcript", async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(${JSON.stringify(FAILED)}) === null`), { timeout: 15_000 });
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("02-new-session");

  // The next turn, under the same settings as before, is answered by a new session.
  await askAgain(window, turn.conversation_id, "A question in the new session", CHOICE);
  await window.waitUntil("the answer of the new session", async () => (await answers()) === 2, { timeout: 60_000 });
}
