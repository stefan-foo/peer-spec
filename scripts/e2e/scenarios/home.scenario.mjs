// Home: the start page and the sidebar's Home row, and a reopened window going back to the
// specification it last showed.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  assertHomeTitleBar,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  titleBarContents,
} from "./fixture-project.mjs";

export const name = "home";
export const description = "show Home, leave it for a specification, reopen the app on that specification and return Home";

const HOME_ROW = "button.sidebar-home-row";
const homeSelected = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(HOME_ROW)})?.getAttribute("data-selected") === "true"`);
const homeShown = (window) => window.evaluate(`document.querySelector("main.home") !== null`);

export async function run(app) {
  await addFixtureProject(app);
  // Nothing is selected after adding a project, and nothing was shown before: Home.
  await app.restart();
  let { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await window.waitForText("New specification…");
  assertHomeTitleBar(await titleBarContents(window));
  await window.screenshot("01-home");
  if (!(await homeSelected(window))) throw new StepFailure("the sidebar's Home row is not selected on Home");
  // Home has the start composer with no project chosen in a fresh window (SPEC-014 D11), and with
  // nothing waiting no strip; the composer itself is checked by the project-discussions scenario.
  const start = await window.evaluate(`({
    composers: document.querySelectorAll("main.home .home-start-composer textarea").length,
    project: document.querySelector("main.home .home-project-button")?.textContent ?? null,
    strips: document.querySelectorAll(".home-waiting").length,
  })`);
  if (start.composers !== 1 || start.project !== "Choose project" || start.strips !== 0) {
    throw new StepFailure(`Home shows ${JSON.stringify(start)}; expected one start composer with "Choose project" and no strip`);
  }
  const cut = await window.truncatedTexts(".home-title, .sidebar-home-row");
  if (cut.length > 0) throw new StepFailure(`Home truncates: ${cut.join(", ")}`);

  // Show a specification: Home leaves, and the Home row is no longer selected. Projects start
  // collapsed (the expansion is not remembered across restarts), so open the project first.
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] .tree-disclosure`);
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("Home to give way to the specification", async () => !(await homeShown(window)));
  if (await homeSelected(window)) throw new StepFailure("the Home row stays selected beside a specification");

  // A reopened window returns to the specification it last showed, not to Home.
  await app.restart();
  ({ window } = app);
  await window.waitForSelector(HOME_ROW, { timeout: 20_000 });
  // The catalog is read first; Home shows until the window has restored its specification.
  await window.waitUntil(
    "the reopened window to leave Home for its last specification",
    async () => !(await homeSelected(window)),
    { timeout: 20_000 },
  );
  if (await homeShown(window)) throw new StepFailure("the reopened window shows Home instead of its last specification");
  // The restored specification is not hidden in a collapsed project.
  await window.waitForName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.screenshot("02-reopened-on-specification");

  // The Home row clears the selection.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home");
  if (!(await homeSelected(window))) throw new StepFailure("the Home row is not selected after choosing it");
  await window.screenshot("03-home-again");
}
