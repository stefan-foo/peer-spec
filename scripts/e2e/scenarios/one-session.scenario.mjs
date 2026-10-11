// SCN-305: Ask queues behind Edit in one worker context; replies retain their origin discussion.
import { randomUUID } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION } from "./fixture-project.mjs";

export const name = "one-session";
export const description = "queue Ask behind a running Edit, show the One session destination, and return the answer to its asking discussion";

async function submit(window, specificationId, body, mode) {
  let draft = await invoke(window, "start_chat_draft", {owner: {Specification: {specification_id: specificationId}}, draft_id: randomUUID()});
  draft = await invoke(window, "save_draft", {draft_id: draft.id, expected_revision: draft.revision, title: body, body});
  await invoke(window, "save_composer_preferences", {draft_id: draft.id, preferences: {
    ...draft.composer_preferences, mode: mode === "Ask" ? "ask" : "agent",
  }});
  const id = randomUUID();
  return invoke(window, "submit_and_act", {request: {draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, mode, target_run: null,
    choice: {model: {provider: "Codex", model_id: "fixture"}, reasoning_effort: "high", integrations: null},
    refinement_id: null}});
}

export async function run(app) {
  const {window} = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", {sort: {projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: []}, query: "", visibility: "Complete"});
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  const releaseFile = join(app.runDirectory, "release-session-turn");
  await installFakeProvider(app, JSON.stringify({answer: "Answer from the one session", proposal: null}), {workSteps: true, releaseFile});
  let activity = await invoke(window, "editing_activity", {specification_id: specification.id});
  await invoke(window, "select_editing_mode", {specification_id: specification.id, revision: activity.revision, mode: "SingleWorker"});
  const edit = await submit(window, specification.id, "Edit request in its own discussion", "Agent");
  await window.waitUntil("the edit to run in One session", async () => {
    activity = await invoke(window, "editing_activity", {specification_id: specification.id});
    return activity.jobs.some((job) => job.conversation_id === edit.conversation_id && job.run.status === "Running");
  }, {timeout: 30_000});
  const ask = await submit(window, specification.id, "Question in another discussion", "Ask");
  await window.waitUntil("Ask to be second including the active Edit", async () => {
    activity = await invoke(window, "editing_activity", {specification_id: specification.id});
    return activity.jobs.some((job) => job.conversation_id === ask.conversation_id && job.session_position === 2 && job.state === "Queued");
  });
  // The row's name also carries its state mark (the running edit), so click the row itself.
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_SPECIFICATION)}] > .tree-row-specification`);
  const panel = '.titlebar-panel-toggle button';
  const expanded = await window.evaluate(`document.querySelector(${JSON.stringify(panel)})?.getAttribute('aria-pressed')`);
  if (expanded !== "true") await window.click(panel);
  await window.waitForText("Question in another discussion");
  const opened = await window.evaluate(`(() => {
    const row = [...document.querySelectorAll('[role=option]')].find((row) => row.textContent.includes('Question in another discussion'));
    if (!row) return false;
    row.click(); return true;
  })()`);
  if (!opened) throw new StepFailure("The asking discussion has no selectable row");
  await window.waitUntil("the queued composer receipt and destination", () => window.evaluate(`(() => {
    const thread = document.querySelector('.discussion-thread');
    return thread?.querySelector('.pending-request-position')?.textContent.includes('In session · 2nd in line') === true
      && thread?.querySelector('.composer-session-destination')?.textContent === 'One session · 2nd in line';
  })()`));
  await window.screenshot("01-ask-second-in-session");
  writeFileSync(releaseFile, "release");
  await window.waitUntil("the answer to reach the asking discussion", async () => {
    const page = await invoke(window, "message_page", {conversation_id: ask.conversation_id, after: 0});
    return page.messages.some((message) => message.id === ask.submission_id && message.body === "Answer from the one session" && message.author !== "LocalHuman");
  }, {timeout: 60_000});
  activity = await invoke(window, "editing_activity", {specification_id: specification.id});
  const contexts = new Set(activity.jobs.filter((job) => [edit.conversation_id, ask.conversation_id].includes(job.conversation_id)).map((job) => job.run.context_id));
  if (contexts.size !== 1) throw new StepFailure("Ask and Edit did not share a worker context");
  const editPage = await invoke(window, "message_page", {conversation_id: edit.conversation_id, after: 0});
  if (editPage.messages.some((message) => message.id === ask.submission_id)) throw new StepFailure("The asking request's answer was also posted to the editing discussion");
  await window.waitUntil("the asking thread to render its answer", () => window.evaluateInFrame(
    '.discussion-thread iframe.content-surface-frame', `document.body.innerText.includes('Answer from the one session')`));
  await window.screenshot("02-answer-in-origin-thread");
}
