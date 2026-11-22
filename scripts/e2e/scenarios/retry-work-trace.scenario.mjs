// Retry from a failed transcript row. File gates hold the replacement attempt before its first
// work event and before its answer, so work observed after settlement cannot pass these checks.
import { existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { fixtureSpecification, openDiscussionRow, TRANSCRIPT } from "./conversation-steps.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";

export const name = "retry-work-trace";
export const description =
  "Retry replaces a failed transcript row with visible working status before any output, then shows the replacement turn's progress and posted answer";

const QUESTION = "Check progress when this turn is retried";
const PROGRESS = "I am checking the requirement again.";
const ANSWER = "The retried check is complete.";

export async function run(app) {
  const { window } = app;
  const retryEnabled = join(app.runDirectory, "retry-enabled");
  const retryStarted = join(app.runDirectory, "retry-started");
  const releaseProgress = join(app.runDirectory, "release-retry-progress");
  const releaseAnswer = join(app.runDirectory, "release-retry-answer");
  const item = (method, value) => ({ emit: { method, params: {
    threadId: "${/params/threadId}", turnId: "fixture-turn", item: value,
  } } });

  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, "   ", { answers: [{
    contains: QUESTION, when: [{ exists: retryEnabled }], finalText: ANSWER,
    workspaceSteps: [
      { touch: retryStarted }, { wait_file: releaseProgress },
      item("item/completed", { id: "retry-progress", type: "agentMessage", phase: "commentary", text: PROGRESS }),
      item("item/started", { id: "retry-check", type: "commandExecution", command: "fixture check", status: "inProgress" }),
      { wait_file: releaseAnswer },
      item("item/completed", { id: "retry-check", type: "commandExecution", command: "fixture check", status: "completed", exitCode: 0 }),
    ],
  }] });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  const first = turn.action.TurnStarted?.run_id;
  if (!first) throw new StepFailure("The question did not start a turn.");
  await openDiscussionRow(window, QUESTION);
  const snapshot = () => invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
  // Exhaust the automatic retry before enabling the manual one. Only an actual Retry click may release it.
  const failed = await window.waitUntil("the automatic retry's failed transcript row", async () => {
    const id = (await snapshot()).latest_run_id;
    if (!id || id === first) return false;
    const ready = await window.evaluateInFrame(TRANSCRIPT, `(() => {
      const row = document.getElementById(${JSON.stringify("work-" + id)});
      return row?.matches(".is-failed") && [...row.querySelectorAll("button")].some(button => button.textContent.trim() === "Retry");
    })()`);
    return ready && id;
  }, { timeout: 90_000 });

  writeFileSync(retryEnabled, "");
  try {
    await window.evaluateInFrame(TRANSCRIPT, `[...document.getElementById(${JSON.stringify("work-" + failed)}).querySelectorAll("button")]
      .find(button => button.textContent.trim() === "Retry").click()`);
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
  } finally {
    writeFileSync(releaseProgress, "");
    writeFileSync(releaseAnswer, "");
  }
}
