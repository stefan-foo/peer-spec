// A failed turn of the person's own agent: a turn that ends without answering is retried once on its
// own (after a 5 s countdown); when the retry fails too, the discussion needs the person until they
// Retry or Dismiss the failure, and neither the failure nor the "need you" count blocks the composer.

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

export const name = "failed-run";
export const description =
  "a turn that ends without answering is retried once on its own; the retry's failure turns the transcript's work line into its failed state, opened on the reason with Retry and Dismiss, with no failure, model line or placeholder in the composer; Dismiss removes it and clears the need-you state, the composer stays usable; screenshots at the default size and at 700 px";

const QUESTION = "Question that fails";
const TRANSCRIPT_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const FAILED = ".discussion-work.is-failed";
const ACTION_BUTTONS = `${FAILED} button.discussion-work-action`;

/** Emulates a window of `width` x `height` CSS pixels, or the real window again when `width` is null. */
async function viewport(window, width, height) {
  if (width === null) {
    await window.send("Emulation.clearDeviceMetricsOverride");
    return;
  }
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  // A reply with no text (only whitespace) is not an answer: it fails the turn.
  await installFakeProvider(app, "   ");

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.waitUntil("the discussion row", async () => window.evaluate(`!![...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}))`), { timeout: 60_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)})).click()`);
  // The turn ends without answering, so the core retries it once after its countdown; the failed
  // state shown is the retry's.
  const firstRun = turn.action.TurnStarted?.run_id;
  if (firstRun === undefined) throw new StepFailure(`The question started no turn: ${JSON.stringify(turn.action)}.`);
  await window.waitUntil(
    "the automatic retry to fail",
    async () => {
      const latest = (await invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id })).latest_run_id;
      return latest !== null && latest !== firstRun && (await invoke(window, "agent_run", { run_id: latest })).status === "Failed";
    },
    { timeout: 90_000 },
  );
  await window.waitUntil(
    "the failed work line in the transcript",
    async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)}).length > 0`).catch(() => false),
    { timeout: 60_000 },
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("01-failed");

  // The failed state, where "Cooking…" was: opened by itself, "Failed" in the error colour with no icon, the
  // reason and the actions in it; the composer shows no failure, model caption or placeholder box.
  const shape = await window.evaluateInFrame(TRANSCRIPT_FRAME, `(() => {
    const work = document.querySelector(${JSON.stringify(FAILED)});
    const toggle = work.querySelector(".discussion-work-status");
    const reason = work.querySelector("li.work-failure > p.work-text");
    return {
      expanded: getComputedStyle(work.querySelector('.discussion-work-steps')).display !== 'none',
      label: toggle.textContent.trim(),
      icons: work.querySelectorAll("svg, img").length,
      cooking: document.body.textContent.includes("Cooking"),
      red: getComputedStyle(toggle).color === getComputedStyle(reason).color,
      reason: reason.textContent.trim(),
      // The reason wraps across the line's width, not a few characters wide.
      reasonWidth: reason.getBoundingClientRect().width,
      line: work.getBoundingClientRect().width,
      buttons: [...work.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)})].map((button) => button.textContent.trim()),
      overflow: document.documentElement.scrollWidth > innerWidth,
    };
  })()`);
  if (!shape.expanded || shape.label !== "Failed" || shape.icons !== 0 || shape.cooking || !shape.red || shape.reason === "" || !/without answering/i.test(shape.reason)
    || shape.reasonWidth < shape.line * 0.6
    || JSON.stringify(shape.buttons) !== JSON.stringify(["Retry", "Dismiss"]) || shape.overflow) {
    throw new StepFailure(`The failed work line reads ${JSON.stringify(shape)}.`);
  }
  const composerArea = await window.evaluate(`(() => ({
    model: document.querySelector('${PANEL_THREAD} .agent-run-status') !== null,
    placeholder: document.querySelector('${PANEL_THREAD} .agent-run-provisional') !== null,
    failure: document.querySelector('${PANEL_THREAD} .agent-run-area [role=alert], ${PANEL_THREAD} .agent-work-line') !== null,
  }))()`);
  if (composerArea.model || composerArea.placeholder || composerArea.failure) {
    throw new StepFailure(`The composer still states the failure: ${JSON.stringify(composerArea)}.`);
  }
  await viewport(window, 700, 700);
  try {
    await new Promise((resolve) => setTimeout(resolve, 300));
    await window.screenshot("01-failed-700");
    const narrow = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.documentElement.scrollWidth > innerWidth`);
    if (narrow) throw new StepFailure("At 700 px the failed work line makes the transcript overflow.");
  } finally {
    await viewport(window, null);
  }

  const snapshot = () => invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
  const before = await snapshot();
  if (before.latest_run_failure_dismissed !== false) throw new StepFailure(`Before Dismiss the snapshot says ${JSON.stringify(before.latest_run_failure_dismissed)}.`);

  await window.evaluateInFrame(TRANSCRIPT_FRAME, `[...document.querySelectorAll(${JSON.stringify(ACTION_BUTTONS)})].find((b) => b.textContent.trim() === "Dismiss").click()`);
  await window.waitUntil("the failed work line to leave the transcript", async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(${JSON.stringify(FAILED)}) === null`), { timeout: 15_000 });
  await new Promise((resolve) => setTimeout(resolve, 300));
  await window.screenshot("02-dismissed");
  const after = await snapshot();
  if (after.latest_run_failure_dismissed !== true) throw new StepFailure(`After Dismiss the snapshot says ${JSON.stringify(after.latest_run_failure_dismissed)}.`);

  // The composer still takes a new message.
  const composer = await window.evaluate(`(() => {
    const field = document.querySelector('${PANEL_THREAD} [contenteditable="true"], ${PANEL_THREAD} textarea');
    return field !== null && !field.hasAttribute("disabled");
  })()`);
  if (!composer) throw new StepFailure("After the failure the thread's composer has no usable field.");
}
