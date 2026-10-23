// Starting, writing during and stopping a turn: while the agent works and the composer is empty its
// round send button is Stop; a draft turns it back into Send (no Steer now button, Send's tooltip
// names Queue and the steering shortcut), and stopping is a regular ending, not a failure: the
// transcript says "Stopped" in a neutral line inside the agent's article, with no error styling or
// empty article. Needs fake-codex.exe.

import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { TRANSCRIPT, FIELD, fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "stop-turn";
export const description =
  "during a held fake-Codex turn the empty composer's send button is Stop and a draft makes it Send again (no Steer now button, Send's tooltip names the platform's keys); Stop ends the turn, the transcript shows a neutral Stopped line with no failure styling or empty article and no error notice appears (needs the fake-codex binary)";

const QUESTION = "Question to stop";
const DRAFT = "A follow-up I am still writing";
const COMPOSER = `${PANEL_THREAD} .composer`;
const STOP = `${COMPOSER} button[aria-label="Stop"]`;
const SEND = `${COMPOSER} button[aria-label="Send"]`;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  // The turn is held (no release file is ever written), so only Stop ends it.
  await installFakeProvider(app, "Never answered", { workSteps: true, releaseFile: join(app.runDirectory, "never-released") });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);
  // The reported command follows Codex's acknowledgement of the turn, which steering needs.
  await window.waitUntil(
    "the turn to report its command",
    async () => ((await invoke(window, "run_work_steps", { run_id: turn.submission_id })) ?? []).length > 0,
    { timeout: 30_000 },
  );
  await window.waitForSelector(STOP, { timeout: 30_000 });
  const empty = await window.evaluate(`(() => ({
    variant: document.querySelector(${JSON.stringify(STOP)}).dataset.variant,
    send: document.querySelector(${JSON.stringify(SEND)}) !== null,
    stop: document.querySelector(${JSON.stringify(STOP)}).textContent.trim(),
  }))()`);
  if (empty.variant !== "prominent" || empty.send || empty.stop !== "") {
    throw new StepFailure(`With an empty composer the send button is not a Stop icon: ${JSON.stringify(empty)}.`);
  }
  await window.screenshot("00-running-empty-stop");

  // Writing during the turn: no Steer now button anywhere in the composer; Send says what Enter and the steering shortcut do.
  await window.click(FIELD);
  await window.type(DRAFT);
  await window.waitUntil("Send to be enabled", () => window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled === false`));
  const controls = await window.evaluate(`(() => ({
    labels: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} .composer-controls button`)})].map((button) => (button.getAttribute("aria-label") ?? button.textContent).trim()),
    send: document.querySelector(${JSON.stringify(SEND)}).title,
    stop: document.querySelector(${JSON.stringify(STOP)}) !== null,
  }))()`);
  if (controls.labels.some((label) => /steer/i.test(label))) {
    throw new StepFailure(`The composer controls still offer Steer: ${JSON.stringify(controls.labels)}.`);
  }
  if (!controls.send.includes("Queue for the next turn (Enter)") || !controls.send.includes("Steer now (Ctrl+Enter)")) {
    throw new StepFailure(`Send's tooltip reads ${JSON.stringify(controls.send)}; expected Queue and Steer now with this platform's keys.`);
  }
  if (controls.stop) throw new StepFailure("Stop is still offered beside a draft; the send button should be Send.");
  await window.screenshot("01-running-with-draft");

  // Emptying the composer makes the send button Stop again; Stop through the UI is a regular ending.
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  await window.waitForSelector(STOP, { timeout: 10_000 });
  await window.click(STOP);
  await window.waitUntil(
    "the run to be stopped",
    async () => (await invoke(window, "agent_run", { run_id: turn.submission_id })).status === "Stopped",
    { timeout: 60_000 },
  );
  await window.waitUntil("the transcript to say Stopped", () =>
    window.evaluateInFrame(TRANSCRIPT, `document.querySelector(".discussion-work.is-stopped") !== null`).catch(() => false),
    { timeout: 30_000 },
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("02-stopped");

  const transcript = await window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector(".discussion-work.is-stopped");
    const summary = work.querySelector(".discussion-work-summary");
    const normal = getComputedStyle(document.body).color;
    return {
      label: summary.textContent.trim(),
      failed: document.querySelectorAll(".is-failed, .work-failure").length,
      muted: getComputedStyle(summary).color !== normal,
      emptyAgentArticles: [...document.querySelectorAll("article.discussion-message.is-agent")]
        .filter((article) => article.querySelector(".discussion-message-body").textContent.trim() === "").length,
    };
  })()`);
  if (!/^Stopped( after \d+m? ?\d*s)?$/.test(transcript.label)) {
    throw new StepFailure(`The stopped line reads ${JSON.stringify(transcript.label)}.`);
  }
  if (transcript.failed !== 0 || !transcript.muted || transcript.emptyAgentArticles !== 0) {
    throw new StepFailure(`The stopped turn is not neutral: ${JSON.stringify(transcript)}.`);
  }

  // No error notice and the composer is idle again (Stop gone, no Retry).
  const composer = await window.evaluate(`(() => ({
    alerts: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} [role=alert]`)})].map((alert) => alert.textContent.trim()),
    stop: document.querySelector(${JSON.stringify(STOP)}) !== null,
    retry: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} button`)})].some((button) => button.textContent.trim() === "Retry"),
  }))()`);
  if (composer.alerts.length > 0) throw new StepFailure(`Stopping raised an error: ${JSON.stringify(composer.alerts)}.`);
  if (composer.stop) throw new StepFailure("Stop is still offered after the turn stopped.");
  if (composer.retry) throw new StepFailure("A stopped turn offers Retry above the composer.");
}
