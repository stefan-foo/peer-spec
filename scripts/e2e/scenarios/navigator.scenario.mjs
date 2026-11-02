// The quieter navigator (SPEC-015 REQ-087, SCN-298): project headers and single-line specification
// rows, no document rows under a selected specification, the project ⋯ menu, and collapse all with
// the specification counts and the collapsed state kept across a restart.

import { cpSync } from "node:fs";
import { dirname, join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "navigator";
export const description = "show three projects in the quiet navigator, select a specification (no document rows), open a project's menu, collapse all, and restart with the projects still collapsed";

const SECOND_PROJECT_NAME = "Second fixture";
const THIRD_PROJECT_NAME = "Third fixture";
const HOME_ROW = "button.sidebar-home-row";

const MENU_ITEMS = [
  "Add specification…",
  "Open project page",
  "Git branches and worktrees…",
  "Specification locations…",
  "Visible specifications…",
  "Rename…",
  "Stop trusting project",
  /^Reveal in /,
  "Close project",
];

/** Adds another project through the Add project dialog; `directory` is a copy of the fixture folder. */
async function addProject(window, label, directory) {
  await window.clickByName("Add project…", { role: "button" });
  await window.waitForName("Add project", { role: "dialog" });
  await window.click(".add-project-dialog input[type=text]:not([placeholder])");
  await window.type(label);
  await window.click('.add-project-dialog input[placeholder="Choose a folder"]');
  await window.type(directory);
  await window.clickByName("Trust", { role: "radio" });
  await window.clickByName("Add", { role: "button" });
  await window.waitForName(label, { role: "treeitem", timeout: 30_000 });
}

/** The tree as the page draws it: each project header's state and the specification rows under it. */
const treeState = `(() => {
  const items = [...document.querySelectorAll('.catalog-tree [role="treeitem"]')];
  return {
    projects: items
      .filter((item) => item.getAttribute("aria-level") === "1" && item.querySelector(".tree-row-project") !== null)
      .map((item) => ({
        expanded: item.getAttribute("aria-expanded") === "true",
        count: item.querySelector(":scope > .tree-row .tree-count")?.textContent ?? null,
      })),
    specifications: items.filter((item) => item.querySelector(":scope > .tree-row-specification") !== null).map((item) => ({
      label: item.getAttribute("aria-label"),
      height: item.querySelector(":scope > .tree-row-specification").getBoundingClientRect().height,
      lines: item.querySelectorAll(":scope > .tree-row .tree-secondary").length,
      marks: item.querySelectorAll(":scope > .tree-row .tree-mark").length,
    })),
    rows: items.length,
    documentRows: items.filter((item) => /\\.md$/.test(item.getAttribute("aria-label") ?? "")).length,
  };
})()`;

export async function run(app) {
  await addFixtureProject(app);
  const { window } = app;
  const parent = dirname(app.projectDirectory);
  for (const [label, folder] of [
    [SECOND_PROJECT_NAME, "second"],
    [THIRD_PROJECT_NAME, "third"],
  ]) {
    const directory = join(parent, folder);
    cpSync(app.projectDirectory, directory, { recursive: true, filter: (source) => !source.endsWith(".git") });
    await addProject(window, label, directory);
  }

  // Three expanded projects, each with its one specification as a single line without a path line.
  // A project's specification row appears once its discovery finishes, after the project row.
  await window.waitUntil("three specification rows", async () => (await window.evaluate(treeState)).specifications.length >= 3, { timeout: 30_000 });
  let tree = await window.evaluate(treeState);
  if (tree.projects.length !== 3 || !tree.projects.every((project) => project.expanded && project.count === null)) {
    throw new StepFailure(`Expected three expanded projects without a count, got ${JSON.stringify(tree.projects)}.`);
  }
  if (tree.specifications.length !== 3) {
    throw new StepFailure(`Expected three specification rows, got ${JSON.stringify(tree.specifications)}.`);
  }
  for (const row of tree.specifications) {
    if (row.height > 30 || row.lines !== 0 || row.marks > 1) {
      throw new StepFailure(`A specification row is not one quiet line: ${JSON.stringify(row)}.`);
    }
  }
  await window.screenshot("01-three-projects");

  // Selecting a specification adds no rows, and no document row appears (REQ-087.3).
  const rowsBefore = tree.rows;
  await window.click('.catalog-tree [role="treeitem"][aria-level="2"]');
  await window.waitUntil("the specification to be selected", async () =>
    (await window.evaluate(`document.querySelector('.catalog-tree [aria-selected="true"] .tree-row-specification') !== null`)),
  );
  await window.waitForSelector(".document-bar", { timeout: 20_000 });
  tree = await window.evaluate(treeState);
  if (tree.rows !== rowsBefore || tree.documentRows !== 0) {
    throw new StepFailure(`Selecting a specification changed the tree: ${rowsBefore} rows before, ${tree.rows} after, ${tree.documentRows} document rows.`);
  }
  await window.screenshot("02-specification-selected");

  // The project's ⋯ menu offers exactly the listed actions (REQ-087.4).
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] .tree-row-project`);
  await window.click(`button[aria-label="Actions for ${FIXTURE_PROJECT_NAME}"]`);
  await window.waitForSelector('[role="menu"]');
  const items = await window.evaluate(`[...document.querySelectorAll('[role="menu"] [role="menuitem"]')].map((item) => item.textContent.trim())`);
  const matches = items.length === MENU_ITEMS.length && MENU_ITEMS.every((expected, index) =>
    expected instanceof RegExp ? expected.test(items[index]) : expected === items[index]);
  if (!matches) throw new StepFailure(`The project menu offers ${JSON.stringify(items)}; expected ${MENU_ITEMS.map(String).join(", ")}.`);
  // The menu keeps its regular weight, whatever the weight of the row that opened it.
  const heavy = await window.evaluate(`[...document.querySelectorAll('[role="menu"] .ps-menu-label')].filter((label) => Number(getComputedStyle(label).fontWeight) > 400).map((label) => label.textContent.trim())`);
  if (heavy.length > 0) throw new StepFailure(`The project menu draws bold entries: ${JSON.stringify(heavy)}.`);
  await window.screenshot("03-project-menu");
  await window.press("Escape");

  // Collapse all (in the Projects menu): every project collapses to its header with its specification count.
  await window.clickByName("Projects", { role: "button" });
  await window.clickByName("Collapse all projects", { role: "menuitem" });
  await window.waitUntil("every project to collapse", async () =>
    (await window.evaluate(treeState)).projects.every((project) => !project.expanded),
  );
  tree = await window.evaluate(treeState);
  if (tree.specifications.length !== 0 || !tree.projects.every((project) => project.count === "1")) {
    throw new StepFailure(`Collapsed projects should hide their rows and show a count of 1: ${JSON.stringify(tree)}.`);
  }
  await window.screenshot("04-collapsed");

  // The collapsed state is saved: a restart on Home (nothing selected) keeps every project collapsed.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home");
  await app.restart();
  const restarted = app.window;
  // A collapsed project's name also carries its specification count, so wait for the rows themselves.
  await restarted.waitUntil("three project rows", async () => (await restarted.evaluate(treeState)).projects.length === 3, { timeout: 30_000 });
  tree = await restarted.evaluate(treeState);
  if (tree.projects.length !== 3 || !tree.projects.every((project) => !project.expanded && project.count === "1")) {
    throw new StepFailure(`After the restart the projects should still be collapsed with counts: ${JSON.stringify(tree.projects)}.`);
  }
  await restarted.screenshot("05-collapsed-after-restart");

  // Expand all brings the rows back.
  await restarted.clickByName("Projects", { role: "button" });
  await restarted.clickByName("Expand all projects", { role: "menuitem" });
  await restarted.waitUntil("every project to expand", async () => {
    const state = await restarted.evaluate(treeState);
    return state.projects.every((project) => project.expanded) && state.specifications.length === 3;
  });
  await restarted.screenshot("06-expanded-again");
}
