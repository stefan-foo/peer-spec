// A failed turn of the person's own agent: the discussion needs them until they Retry or Dismiss
// the failure, and neither the failure nor the "need you" count blocks the composer.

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
  "a failed turn shows Retry, Open settings and Dismiss; Dismiss clears the need-you state and keeps the run, the composer stays usable";

const QUESTION = "Question that fails";
const ACTIONS = `${PANEL_THREAD} .agent-run-failure-actions`;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  // A final answer that is not the structured result the core asks for fails the turn.
  await installFakeProvider(app, "this is not the structured answer");

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, QUESTION);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.waitUntil("the discussion row", async () => window.evaluate(`!![...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}))`), { timeout: 60_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)})).click()`);
  await window.waitForSelector(ACTIONS, { timeout: 60_000 });
  await window.screenshot("01-failed");

  const labels = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(ACTIONS)} + " button")].map((b) => b.textContent.trim())`);
  if (!labels.includes("Dismiss") || !labels.includes("Open settings") || !labels.includes("Retry")) {
    throw new StepFailure(`The failure line offers ${JSON.stringify(labels)}; expected Retry, Open settings and Dismiss.`);
  }
  const overflow = await window.evaluate(`(() => {
    const bar = document.querySelector(${JSON.stringify(ACTIONS)});
    const rect = bar.getBoundingClientRect();
    const frame = bar.closest("[role=region], aside, section, div").getBoundingClientRect();
    return { right: rect.right, frameRight: window.innerWidth, scrollW: document.documentElement.scrollWidth, innerW: window.innerWidth, height: rect.height };
  })()`);
  if (overflow.scrollW > overflow.innerW) throw new StepFailure(`The failure line makes the page overflow: ${JSON.stringify(overflow)}.`);

  const needs = async () => {
    const group = await invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
    return group;
  };
  const before = await needs();
  if (before.latest_run_failure_dismissed !== false) throw new StepFailure(`Before Dismiss the snapshot says ${JSON.stringify(before.latest_run_failure_dismissed)}.`);

  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(ACTIONS)} + " button")].find((b) => b.textContent.trim() === "Dismiss").click()`);
  await window.waitUntil("the failure line to close", async () => window.evaluate(`document.querySelector(${JSON.stringify(ACTIONS)}) === null`), { timeout: 15_000 });
  await window.screenshot("02-dismissed");
  const after = await needs();
  if (after.latest_run_failure_dismissed !== true) throw new StepFailure(`After Dismiss the snapshot says ${JSON.stringify(after.latest_run_failure_dismissed)}.`);

  // The composer still takes a new message.
  const composer = await window.evaluate(`(() => {
    const field = document.querySelector('${PANEL_THREAD} [contenteditable="true"], ${PANEL_THREAD} textarea');
    return field !== null && !field.hasAttribute("disabled");
  })()`);
  if (!composer) throw new StepFailure("After the failure the thread's composer has no usable field.");
}
