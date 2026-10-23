// Stopping a turn that already changed files keeps them as a suggestion: during a held fake-Codex
// Request edit turn that wrote a file into its workspace and streamed the start of its answer, the
// empty composer's send button is Stop; Stop ends the turn as one neutral "Stopped" line with the
// partial answer muted below it, the change card lists the file, no Retry and no provisional bubble
// show above the composer. Needs fake-codex.exe.

import { randomUUID } from "node:crypto";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { postDigest } from "./agent-edit.mjs";
import { TRANSCRIPT, fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "stop-keeps-edits";
export const description =
  "a held fake-Codex Request edit turn writes a file and streams part of its answer; with an empty composer the send button is Stop, Stop ends the turn as one neutral Stopped line with the partial answer muted below it, the file is a change card and no Retry or provisional bubble shows above the composer (needs the fake-codex binary)";

const TITLE = "Stop after edits";
const PARTIAL = "Half of the answer so far";
const COMPOSER = `${PANEL_THREAD} .composer`;
const STOP = `${COMPOSER} button[aria-label="Stop"]`;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const specification = await fixtureSpecification(window);
  // The new thread writes the agent's copy before the turn is held; the turn is never released.
  await installFakeProvider(app, PARTIAL, {
    threadSteps: [{ write: { path: "stopped-notes.md", contents: "# Notes the agent wrote before the stop\n" } }],
    stream: { answerChunks: [PARTIAL] },
    releaseFile: join(app.runDirectory, "never-released"),
  });

  const body = "Write the notes, then keep going.";
  const draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specification.id } }, draft_id: randomUUID() });
  const saved = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: TITLE, body });
  const receipt = await invoke(window, "submit_and_act", { request: { draft_id: saved.id, draft_revision: saved.revision,
    submission_id: randomUUID(), content_digest: postDigest(body), to: { kind: "chat" }, answer_only: false, choice: null, refinement_id: null } });
  const runId = randomUUID();
  await invoke(window, "begin_agent_action", { conversation_id: receipt.conversation_id, run_id: runId,
    expected_message_version: 1, trigger_message_id: receipt.message_id, intent: "RequestEdit", refinement_proposal_id: null });
  await window.waitUntil("the turn to stream its partial answer", async () =>
    (await invoke(window, "agent_run", { run_id: runId })).provisional_text.includes(PARTIAL), { timeout: 30_000 });

  await openDiscussionRow(window, TITLE);
  await window.waitForSelector(STOP, { timeout: 30_000 });
  const running = await window.evaluate(`(() => {
    const stop = document.querySelector(${JSON.stringify(STOP)});
    return { prominent: stop.dataset.variant, send: document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Send"]`)}) !== null,
      stops: document.querySelectorAll(${JSON.stringify(`${COMPOSER} button[aria-label="Stop"]`)}).length };
  })()`);
  if (running.prominent !== "prominent" || running.send || running.stops !== 1) {
    throw new StepFailure(`With an empty composer the send button is not Stop: ${JSON.stringify(running)}.`);
  }
  await window.screenshot("01-running-stop-in-send-place");

  await window.click(STOP);
  await window.waitUntil("the run to be stopped", async () =>
    (await invoke(window, "agent_run", { run_id: runId })).status === "Stopped", { timeout: 60_000 });
  await window.waitForSelector(`${PANEL_THREAD} .change-card`, { timeout: 30_000 });
  await window.waitUntil("the transcript to say Stopped with the partial answer", () =>
    window.evaluateInFrame(TRANSCRIPT, `(() => {
      const work = document.querySelector(".discussion-work.is-stopped");
      return work !== null && work.nextElementSibling?.matches(".discussion-work-interim") === true;
    })()`).catch(() => false), { timeout: 30_000 });
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("02-stopped-with-suggestion");

  const transcript = await window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector(".discussion-work.is-stopped");
    const interim = work.nextElementSibling;
    const normal = getComputedStyle(document.body).color;
    return { label: work.querySelector(".discussion-work-summary").textContent.trim(),
      interim: interim.textContent.trim(), muted: getComputedStyle(interim).color !== normal,
      failed: document.querySelectorAll(".is-failed, .work-failure").length,
      stopped: document.querySelectorAll(".discussion-work.is-stopped").length };
  })()`);
  if (!/^Stopped( after \d+m? ?\d*s)?$/.test(transcript.label) || transcript.label === "Stopped after 0s") {
    throw new StepFailure(`The stopped line reads ${JSON.stringify(transcript.label)}.`);
  }
  if (!transcript.interim.includes(PARTIAL) || !transcript.muted || transcript.failed !== 0 || transcript.stopped !== 1) {
    throw new StepFailure(`The stopped turn does not read as one muted line with its partial answer: ${JSON.stringify(transcript)}.`);
  }
  const composer = await window.evaluate(`(() => ({
    files: [...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} .change-card .change-card-path`)})].map((path) => path.textContent),
    title: document.querySelector(${JSON.stringify(`${PANEL_THREAD} .change-card .change-card-title`)})?.textContent ?? "",
    retry: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} button`)})].some((button) => button.textContent.trim() === "Retry"),
    provisional: document.querySelector(${JSON.stringify(`${COMPOSER} .agent-run-provisional`)}) !== null,
    alerts: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} [role=alert]`)})].map((alert) => alert.textContent.trim()),
    stop: document.querySelector(${JSON.stringify(STOP)}) !== null,
  }))()`);
  if (!composer.title.includes("stopped-notes.md") && !composer.files.includes("stopped-notes.md")) {
    throw new StepFailure(`The stopped turn's change card reads ${JSON.stringify(composer)}.`);
  }
  if (composer.retry || composer.provisional || composer.alerts.length > 0 || composer.stop) {
    throw new StepFailure(`Above the composer after the stop: ${JSON.stringify(composer)}.`);
  }
  const proposal = await invoke(window, "agent_run_proposal", { run_id: runId });
  if (proposal === null || !proposal.affected_paths.includes("stopped-notes.md")) {
    throw new StepFailure(`The stopped run's suggestion is ${JSON.stringify(proposal)}.`);
  }
}
