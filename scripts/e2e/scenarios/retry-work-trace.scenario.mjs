// Retry from a failed transcript row. File gates hold the replacement attempt before its first
// work event and before its answer, so work observed after settlement cannot pass these checks.
import { existsSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, fixtureProbeRules, installFakeProvider, invoke } from "./fake-provider.mjs";
import { fixtureSpecification, messageCounts, openDiscussionRow, TRANSCRIPT } from "./conversation-steps.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "retry-work-trace";
export const description =
  "Retry replaces a failed transcript row with visible working status before any output, then shows the replacement turn's progress and posted answer";

const QUESTION = "Check progress when this turn is retried";
const PROGRESS = "I am checking the requirement again.";
const ANSWER = "The retried check is complete.";

export async function run(app) {
  await traceReplacement(app, "personal-retry");
}

/** Holds the replacement behind the same output gates for Retry, a queue restart and Dismiss then Play. */
export async function traceReplacement(app, recovery) {
  const { window } = app;
  const queued = recovery === "queued-retry";
  const play = recovery === "dismiss-play";
  const setupFailure = join(app.runDirectory, "refuse-setup");
  const retryEnabled = join(app.runDirectory, "retry-enabled");
  const retryStarted = join(app.runDirectory, "retry-started");
  const releaseProgress = join(app.runDirectory, "release-retry-progress");
  const releaseAnswer = join(app.runDirectory, "release-retry-answer");
  const item = (method, value) => ({ emit: { method, params: {
    threadId: "${/params/threadId}", turnId: "fixture-turn", item: value,
  } } });

  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const activity = await invoke(window, "editing_activity", { specification_id: specification.id });
  await invoke(window, "select_editing_mode", { specification_id: specification.id, revision: activity.revision,
    mode: queued ? "SequentialSessions" : "ParallelSessions" });
  if (play || queued) writeFileSync(setupFailure, "");
  await installFakeProvider(app, "   ", { accountRules: play ? fixtureProbeRules(setupFailure) : [{
    method: "turn/start", when: [{ exists: setupFailure }],
    steps: [{ error: { code: -32603, message: "Fixture sign-in expired", data: { codexErrorInfo: "unauthorized" } } }],
  }], answers: [{
    contains: play ? "" : QUESTION, when: [{ exists: retryEnabled }], finalText: ANSWER,
    workspaceSteps: [
      { touch: retryStarted }, { wait_file: releaseProgress },
      item("item/completed", { id: "retry-progress", type: "agentMessage", phase: "commentary", text: PROGRESS }),
      item("item/started", { id: "retry-check", type: "commandExecution", command: "fixture check", status: "inProgress" }),
      { wait_file: releaseAnswer },
      item("item/completed", { id: "retry-check", type: "commandExecution", command: "fixture check", status: "completed", exitCode: 0 }),
    ],
  }] });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION, undefined, { answerOnly: !play && !queued });
  const first = queued ? turn.action.Queued?.job_id : turn.action.TurnStarted?.run_id;
  if (!first) throw new StepFailure("The initial request did not reach the expected execution mode.");
  await openDiscussionRow(window, QUESTION);
  const snapshot = () => invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
  // The no-output case exhausts its automatic retry. Setup failures wait for the person immediately.
  const action = play ? "Dismiss" : "Retry";
  const failed = await window.waitUntil("the actionable failed transcript row", async () => {
    const id = (await snapshot()).latest_run_id;
    if (!id) return false;
    if (recovery === "personal-retry" ? id === first : id !== first) return false;
    const ready = await window.evaluateInFrame(TRANSCRIPT, `(() => {
      const row = document.getElementById(${JSON.stringify("work-" + id)});
      const buttons = [...(row?.querySelectorAll("button") ?? [])].map(button => button.textContent.trim());
      return row?.matches(".is-failed") && buttons.includes(${JSON.stringify(action)})
        && (!${play || queued} || buttons.includes("Open settings"))
        && (!${play} || row.innerText.includes("test repository"))
        && (!${queued} || !buttons.includes("Dismiss"));
    })()`);
    return ready && id;
  }, { timeout: 90_000 });

  writeFileSync(retryEnabled, "");
  if (play || queued) unlinkSync(setupFailure);
  try {
    await window.evaluateInFrame(TRANSCRIPT, `[...document.getElementById(${JSON.stringify("work-" + failed)}).querySelectorAll("button")]
      .find(button => button.textContent.trim() === ${JSON.stringify(action)}).click()`);
    if (play) {
      const button = `${PANEL_THREAD} button[aria-label="Continue conversation"]:enabled`;
      await window.waitForSelector(button);
      if ((await snapshot()).latest_run_id !== failed) throw new StepFailure("Dismiss started another personal turn.");
      await window.click(button);
    }
    await window.waitUntil("the replacement provider to reach its first output gate", () => existsSync(retryStarted), { timeout: 60_000 });
    const id = (await snapshot()).active_run_id;
    if (!id || id === failed) throw new StepFailure("Retry did not admit a replacement run.");
    const row = `document.getElementById(${JSON.stringify("work-" + id)})`;
    await window.waitUntil("the retry's visible working status before its first output", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
      const work = ${row};
      const label = work?.querySelector(".discussion-work-label");
      return work?.matches(".is-running") && label?.checkVisibility() && label.textContent.trim().length > 0
        && !document.querySelector(".discussion-work.is-failed");
    })()`));
    await window.screenshot("01-retry-before-output");

    writeFileSync(releaseProgress, "");
    await window.waitUntil("the retry's visible commentary while its final answer is held", () => window.evaluateInFrame(TRANSCRIPT,
      `[...(${row}?.querySelectorAll(".work-commentary .work-text") ?? [])].some(line => line.checkVisibility() && line.innerText.includes(${JSON.stringify(PROGRESS)}))`));
    await window.screenshot("02-retry-progress");

    writeFileSync(releaseAnswer, "");
    await window.waitUntil("the retry's posted answer to replace the live trace", () => window.evaluateInFrame(TRANSCRIPT,
      `document.getElementById(${JSON.stringify("message-" + id)})?.innerText.includes(${JSON.stringify(ANSWER)}) && !document.querySelector(".discussion-work.is-running, .discussion-work.is-failed")`),
    { timeout: 60_000 });
    const counts = await messageCounts(window, specification.id);
    if (counts.human !== 1 || counts.agent !== 1)
      throw new StepFailure(`Expected one request and one answer after recovery, observed ${JSON.stringify(counts)}.`);
  } finally {
    writeFileSync(releaseProgress, "");
    writeFileSync(releaseAnswer, "");
  }
}
