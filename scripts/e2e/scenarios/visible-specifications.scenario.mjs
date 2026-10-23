// Visible specifications: the dialog's search field narrows the list by title or path, a choice
// made while a filter hides other rows keeps them selected, and Save shows exactly the chosen ones.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, FIXTURE_SPECIFICATION } from "./fixture-project.mjs";

export const name = "visible-specifications";
export const description =
  "search the Visible specifications dialog, uncheck All specifications and one specification while a filter hides the others, save, and check the navigator shows the two chosen ones";

const OTHERS = ["E2E-002-alpha", "E2E-003-beta"];
const DIALOG = ".add-project-dialog";
const LIST = `${DIALOG} .visibility-list`;

function writeSpecification(projectDirectory, id) {
  const folder = join(projectDirectory, ".specs", id);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "requirements.md"), `# ${id} requirements\n\nRequirements of ${id}.\n`);
  writeFileSync(join(folder, "design.md"), `# ${id} design\n\nDesign of ${id}.\n`);
}

/** The dialog's rows: title and checked state. */
const rows = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${LIST} input[type=checkbox]`)})].map((box) => ({
    title: box.closest("label").querySelector(".visibility-name > span")?.textContent ?? "",
    checked: box.checked,
    disabled: box.disabled,
  }))`);

/** The specification rows of the navigator. */
const navigatorRows = (window) =>
  window.evaluate(`[...document.querySelectorAll('.catalog-tree [role="treeitem"]')].filter((item) => item.querySelector(":scope > .tree-row-specification") !== null).map((item) => item.getAttribute("aria-label"))`);

export async function run(app) {
  const { window } = app;
  for (const id of OTHERS) writeSpecification(app.projectDirectory, id);
  await addFixtureProject(app);
  await window.waitUntil("the three specifications in the navigator", async () => (await navigatorRows(window)).length === 3, { timeout: 30_000 });

  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] .tree-row-project`);
  await window.click(`button[aria-label="Actions for ${FIXTURE_PROJECT_NAME}"]`);
  await window.clickByName("Visible specifications…", { role: "menuitem" });
  await window.waitUntil("the dialog to list three specifications", async () => (await rows(window)).length === 3);
  const initial = await rows(window);
  if (!initial.every((row) => row.checked && row.disabled)) {
    throw new StepFailure(`All specifications should be chosen by default: ${JSON.stringify(initial)}.`);
  }
  await window.screenshot("01-visible-specifications");

  // The search matches the title or the path.
  await window.click(`${DIALOG} input[aria-label="Find specification"]`);
  await window.type("beta");
  await window.waitUntil("the list to filter to one row", async () => (await rows(window)).length === 1);
  await window.screenshot("02-filtered");
  await window.press("a", { ctrl: true });
  await window.type("zzz-nothing");
  await window.waitUntil("the list to show no match", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(LIST)}).textContent.includes("No matching specifications")`),
  );
  await window.screenshot("03-no-match");
  await window.press("a", { ctrl: true });
  await window.type(".specs/e2e-002");
  await window.waitUntil("the path search to find one row", async () => (await rows(window)).length === 1);

  // Choose specifications while only one row is shown: the hidden rows keep their choice.
  await window.clickByName("All specifications", { role: "checkbox" });
  await window.click(`${DIALOG} input[aria-label="Find specification"]`);
  await window.press("a", { ctrl: true });
  await window.type("beta");
  await window.waitUntil("the list to filter to one row", async () => (await rows(window)).length === 1);
  await window.click(`${LIST} input[type=checkbox]`);
  await window.click(`${DIALOG} input[aria-label="Find specification"]`);
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  await window.waitUntil("the list to show every row", async () => (await rows(window)).length === 3);
  const chosen = await rows(window);
  if (chosen.filter((row) => row.checked).length !== 2 || chosen.find((row) => row.title.includes("beta"))?.checked) {
    throw new StepFailure(`Unchecking one specification under a filter should leave the other two chosen: ${JSON.stringify(chosen)}.`);
  }
  await window.screenshot("04-chosen");

  await window.clickByName("Save", { role: "button" });
  await window.waitUntil("the dialog to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  await window.waitUntil("the navigator to show the two chosen specifications", async () => (await navigatorRows(window)).length === 2, { timeout: 20_000 });
  const shown = await navigatorRows(window);
  if (shown.some((label) => label.includes("beta")) || !shown.some((label) => label.includes(FIXTURE_SPECIFICATION))) {
    throw new StepFailure(`The navigator shows ${JSON.stringify(shown)} after saving; expected the fixture and alpha, not beta.`);
  }
}
