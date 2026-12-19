// Exercise the actual two-minute deadline. Keep this out of the default suite.
import { unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { fixtureSpecification, messageCounts, openDiscussionRow, TRANSCRIPT } from "./conversation-steps.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";

export const name = "codex-sandbox-timeout";
export const explicitOnly = true;
export const description = "A stalled Codex sandbox check leaves one failed request for manual Retry";

const QUESTION = "Check sandbox startup";
const ANSWER = "Recovery confirmed";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const gate = join(app.runDirectory, "hold-probe");
  writeFileSync(gate, "");
  await installFakeProvider(app, ANSWER, { accountRules: [{
    method: "command/exec", when: [{ exists: gate }], steps: [{ stall: true }],
  }] });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  const id = turn.action.TurnStarted?.run_id;
  if (!id) throw new StepFailure("The fixture request did not start.");
  await openDiscussionRow(window, QUESTION);
  const failure = await window.waitUntil("sandbox deadline", async () => {
    const run = await invoke(window, "agent_run", { run_id: id });
    return run.status === "Failed" && run;
  }, { timeout: 155_000 });
  if (failure.failure_kind !== "ProviderSetup" || !failure.error?.includes("command/exec")) {
    throw new StepFailure("The stalled sandbox check did not identify the failed setup request.");
  }
  const retry = `[...(document.getElementById(${JSON.stringify("work-" + id)})?.querySelectorAll("button") ?? [])]
    .find(button => button.textContent.trim() === "Retry")`;
  await window.waitUntil("manual Retry on the original run", () => window.evaluateInFrame(TRANSCRIPT, "!!" + retry));
  const snapshot = await invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
  if (snapshot.latest_run_id !== id || snapshot.active_run_id) throw new StepFailure("The stalled probe was retried automatically.");
  await window.screenshot("sandbox-timeout");
  unlinkSync(gate);
  await window.evaluateInFrame(TRANSCRIPT, retry + ".click()");
  await window.waitUntil("a posted reply after Retry", () => window.evaluateInFrame(TRANSCRIPT,
    `document.body.innerText.includes(${JSON.stringify(ANSWER)}) && !document.querySelector(".discussion-work.is-running")`),
  { timeout: 30_000 });
  const counts = await messageCounts(window, specification.id);
  if (counts.human !== 1 || counts.agent !== 1) throw new StepFailure("Expected one question and one reply after Retry.");
  await window.screenshot("sandbox-retried");
}
