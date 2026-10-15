// The run line's Run details (ⓘ) in a discussion's composer: after a scripted turn, resting the
// pointer on it shows the run's details on top of everything, and clicking it keeps them open.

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

export const name = "run-details";
export const description =
  "after a scripted turn, hovering the run line's Run details shows its details on top, and clicking it keeps them open until Escape";

const QUESTION = "Question about run details";
const BUTTON = `${PANEL_THREAD} button[aria-label="Run details"]`;

/** Whether the details are open and drawn on top: the element at their centre belongs to them. */
const detailsShown = (window) =>
  window.evaluate(`(() => {
    const shown = [...document.querySelectorAll('[role="tooltip"], .ps-info-popover')]
      .find((element) => element.textContent.includes("fixture"));
    if (shown === undefined) return { open: false };
    const rect = shown.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + Math.min(rect.height / 2, 12));
    return { open: true, onTop: hit !== null && shown.contains(hit), width: rect.width, height: rect.height };
  })()`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  await installFakeProvider(app, JSON.stringify({ answer: "Answer with details", proposal: null }));

  const turn = await ask(window, specification.id, QUESTION);
  await window.waitUntil("the answer to arrive", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.body === "Answer with details" && message.author !== "LocalHuman");
  }, { timeout: 60_000 });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const opened = await window.evaluate(`(() => {
    const row = [...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}));
    if (!row) return false;
    row.click(); return true;
  })()`);
  if (!opened) throw new StepFailure("The discussion has no selectable row");
  await window.waitForSelector(BUTTON, { timeout: 30_000 });

  const centre = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(BUTTON)}).getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  await window.hoverAt(centre.x, centre.y);
  await window.waitUntil("the details to show on hover", async () => (await detailsShown(window)).open, { timeout: 5_000 });
  const hovered = await detailsShown(window);
  await window.screenshot("01-hover");
  if (!hovered.onTop) throw new StepFailure(`The details open on hover but are covered: ${JSON.stringify(hovered)}.`);

  await window.click(BUTTON);
  const clicked = await detailsShown(window);
  await window.screenshot("02-click");
  if (!clicked.open || !clicked.onTop) throw new StepFailure(`Clicking Run details does not show them: ${JSON.stringify(clicked)}.`);

  await window.press("Escape");
  await window.waitUntil("the details to close", async () => !(await detailsShown(window)).open);
}
