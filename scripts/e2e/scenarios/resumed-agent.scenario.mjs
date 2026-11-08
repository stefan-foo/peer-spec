// A queued request resumed in an already open discussion must show its live work there.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "resumed-agent";
export const description = "resuming a paused request shows Cooking, streamed steps and its answer in the already open discussion";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  const frame = `${PANEL_THREAD} iframe.content-surface-frame`;
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  for (const mode of ["SequentialSessions", "SingleWorker"]) {
    const releaseFile = join(app.runDirectory, `release-resumed-${mode}`);
    await installFakeProvider(app, "The resumed answer.", {
      releaseFile,
      stream: { reasoning: ["Checking the resumed request."], answerChunks: ["The agent is working on the resumed request."] },
    });
    let activity = await invoke(window, "editing_activity", { specification_id: specification.id });
    activity = await invoke(window, "select_editing_mode", { specification_id: specification.id, revision: activity.revision, mode });
    await invoke(window, "pause_editing_queue", { specification_id: specification.id, revision: activity.revision });
    const title = `Resume the ${mode} request`;
    const body = `${title}\n\n${Array.from({ length: 35 }, (_, index) => `Context paragraph ${index + 1}: keep the request visible while the agent resumes.`).join('\n\n')}`;
    let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specification.id } }, draft_id: randomUUID() });
    draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title, body });
    await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } } });
    const submissionId = randomUUID();
    const receipt = await invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision, submission_id: submissionId, content_digest: submissionId, to: { kind: "own_agent" }, answer_only: false, choice: { model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null }, refinement_id: null } });
    await window.waitUntil("the paused discussion row", () => window.evaluate(`!![...document.querySelectorAll('${PANEL} [role=option]')].find(row => row.textContent.includes(${JSON.stringify(title)}))`));
    await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find(row => row.textContent.includes(${JSON.stringify(title)})).click()`);
    await window.waitUntil("the paused request in its original discussion", () => window.evaluate(`document.querySelector('${PANEL_THREAD} .queue-paused') !== null`));
    await window.waitUntil("the transcript to stay scrolled above its work", async () => {
      await window.evaluate(`document.querySelector('${PANEL_THREAD} .content-surface-scroller').scrollTo({ top: 0, behavior: 'instant' })`);
      await new Promise(resolve => setTimeout(resolve, 300));
      return window.evaluate(`(() => { const scroller = document.querySelector('${PANEL_THREAD} .content-surface-scroller'); return scroller.scrollTop < 5 && scroller.scrollHeight - scroller.clientHeight > 200; })()`);
    });
    await window.screenshot(`${mode}-paused`);
    await window.click(`${PANEL_THREAD} .queue-paused-actions button:last-child`);
    await window.waitUntil("the resumed run to start", async () => {
      activity = await invoke(window, "editing_activity", { specification_id: specification.id });
      return activity.jobs.some(job => job.conversation_id === receipt.conversation_id && job.run.status === "Running");
    }, { timeout: 30_000 });
    await window.waitUntil("the resumed request's live work inside its open discussion", () => window.evaluateInFrame(frame,
      `document.querySelector('.discussion-work')?.textContent.includes('Cooking') && document.body.innerText.includes('The agent is working on the resumed request.')`
    ), { timeout: 15_000 });
    try {
      await window.waitUntil("the resumed work to be in view", () => window.evaluate(`(() => { const scroller = document.querySelector('${PANEL_THREAD} .content-surface-scroller'); return scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop < 40; })()`), { timeout: 5_000 });
      await window.screenshot(`${mode}-working-dark`);
      await window.setAppearance("Light");
      await window.screenshot(`${mode}-working-light`);
      await window.emulateViewport(900, 700);
      await window.waitUntil("the narrow transcript to keep resumed work visible", () => window.evaluate(`(() => { const scroller = document.querySelector('${PANEL_THREAD} .content-surface-scroller'); return scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop < 40; })()`));
      await window.screenshot(`${mode}-working-narrow`);
      await window.emulateViewport(null);
      await window.setAppearance("Dark");
    } catch (error) {
      await window.screenshot(`${mode}-failed-visibility`);
      console.log("Resume visibility:", await window.evaluate(`(() => { const scroller = document.querySelector('${PANEL_THREAD} .content-surface-scroller'); return { top: scroller.scrollTop, room: scroller.scrollHeight - scroller.clientHeight }; })()`));
      throw error;
    } finally {
      writeFileSync(releaseFile, "release");
    }
    await window.waitUntil("the resumed answer in the same discussion", () => window.evaluateInFrame(frame, `document.querySelector('.discussion-message.is-agent .discussion-message-body')?.textContent.includes('The resumed answer.')`), { timeout: 30_000 });
    await window.screenshot(`${mode}-answered`);
    await window.clickByName("Back to list", { role: "button" });
  }
}
