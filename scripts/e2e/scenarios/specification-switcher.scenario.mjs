// The specification switcher (Ctrl+P): specifications read in another project are listed under
// "Recent in other projects" with their title and project, the heading is absent when there are
// none, a choice shows that specification, and the filter narrows both sections.

import { cpSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument, READER_FRAME } from "./fixture-project.mjs";

export const name = "specification-switcher";
export const description =
  "read a specification in a second project, then open the switcher in the first: Recent in other projects lists it with its title and project, a filter narrows it, a choice shows it; no heading before anything was read elsewhere";

const SECOND_PROJECT_NAME = "Second fixture on worktree feature/a-long-branch-name-here";
const OTHER_SPECIFICATION = "E2E-009-other-project";

const RECENT_HEADING = "Recent in other projects";

/** The open menu as drawn: its section headers, and each entry's label, project label and box. */
const menuContents = `(() => {
  const menu = document.querySelector(".ps-menu");
  const box = menu.getBoundingClientRect();
  return {
    headers: [...menu.querySelectorAll(".ps-menu-header")].map((header) => header.textContent),
    items: [...menu.querySelectorAll(".ps-menu-item")].map((item) => {
      const label = item.querySelector(".ps-menu-label");
      const rect = label.getBoundingClientRect();
      return {
        label: item.getAttribute("aria-label") ?? label.firstChild?.textContent ?? "",
        project: item.querySelector(".ps-menu-label small")?.textContent ?? null,
        labelWidth: rect.width,
        rowHeight: item.getBoundingClientRect().height,
        visible: rect.bottom <= box.bottom + 1 && rect.top >= box.top - 1,
      };
    }),
    scrolls: menu.scrollHeight > menu.clientHeight + 1,
  };
})()`;

/** The second project: a copy of the fixture (without its Git data) whose one specification has another name. */
function addSecondProjectFolder(app) {
  const directory = join(dirname(app.projectDirectory), "second");
  cpSync(app.projectDirectory, directory, { recursive: true, filter: (source) => !source.endsWith(".git") });
  const specifications = join(directory, ".specs");
  renameSync(join(specifications, FIXTURE_SPECIFICATION), join(specifications, OTHER_SPECIFICATION));
  // A specification read for the first time opens at its design.
  const design = join(specifications, OTHER_SPECIFICATION, "design.md");
  writeFileSync(design, readFileSync(design, "utf8").replace("# E2E-001 Design", "# E2E-009 Design"));
  return directory;
}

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

const closeMenu = async (window) => {
  await window.press("Escape");
  await window.waitUntil("the switcher to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
};

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // Nothing was read in another project yet: no heading and no entry for it.
  await window.press("p", { ctrl: true });
  await window.waitForSelector(".ps-menu-filter-field");
  let menu = await window.evaluate(menuContents);
  if (menu.headers.includes(RECENT_HEADING)) {
    throw new StepFailure(`The switcher shows ${JSON.stringify(RECENT_HEADING)} before anything was read in another project: ${JSON.stringify(menu)}.`);
  }
  await closeMenu(window);

  // Read the second project's specification, then return to the first.
  await addProject(window, SECOND_PROJECT_NAME, addSecondProjectFolder(app));
  await window.clickByName(OTHER_SPECIFICATION, { role: "treeitem", timeout: 30_000 });
  await window.waitUntil("the second specification to be shown", async () =>
    (await window.evaluate(`document.querySelector(".titlebar-crumb-specification")?.textContent ?? ""`)).includes(OTHER_SPECIFICATION),
  { timeout: 20_000 });
  // A reading is recorded once the document is shown, so wait for it before leaving.
  try {
    await window.waitUntil("the second specification's document to be read", () =>
      window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes("E2E-009 Design") ?? false`),
    { timeout: 20_000 });
  } catch (error) {
    await window.screenshot("00-second-document-not-shown");
    throw new StepFailure(`${error.message} The reader reads ${JSON.stringify(await window.evaluate(`document.querySelector("main.reader")?.innerText ?? null`))}.`);
  }
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the first specification to be shown", async () =>
    (await window.evaluate(`document.querySelector(".titlebar-crumb-specification")?.textContent ?? ""`)).includes(FIXTURE_SPECIFICATION),
  { timeout: 20_000 });

  await window.press("p", { ctrl: true });
  await window.waitForSelector(".ps-menu-filter-field");
  // The recent list is read when the menu opens or the catalog changes; give the reading history a moment.
  try {
    await window.waitUntil(`${JSON.stringify(RECENT_HEADING)} to list ${OTHER_SPECIFICATION}`, async () => {
      menu = await window.evaluate(menuContents);
      return menu.items.some((item) => item.label === OTHER_SPECIFICATION);
    }, { timeout: 15_000 });
  } catch (error) {
    await window.screenshot("00-switcher-without-recent");
    throw new StepFailure(`${error.message} The menu holds ${JSON.stringify(menu)}.`);
  }
  if (!menu.headers.includes(RECENT_HEADING)) {
    throw new StepFailure(`The switcher lists ${OTHER_SPECIFICATION} without the heading ${JSON.stringify(RECENT_HEADING)}: ${JSON.stringify(menu)}.`);
  }
  await window.screenshot("01-switcher-recent");
  const entry = menu.items.find((item) => item.label === OTHER_SPECIFICATION);
  if (entry.project !== SECOND_PROJECT_NAME) {
    throw new StepFailure(`The recent entry names the project ${JSON.stringify(entry.project)}; expected ${JSON.stringify(SECOND_PROJECT_NAME)}.`);
  }
  if (entry.labelWidth < 100 || entry.rowHeight > 60 || !entry.visible) {
    throw new StepFailure(`The recent entry is not readable: ${JSON.stringify(entry)}.`);
  }

  // The filter narrows the recent section as well.
  await window.click(".ps-menu-filter-field");
  await window.type("other");
  await window.waitUntil("the filter to keep only the recent entry", async () => {
    const filtered = await window.evaluate(menuContents);
    return filtered.items.some((item) => item.label === OTHER_SPECIFICATION) && !filtered.items.some((item) => item.label === FIXTURE_SPECIFICATION);
  });
  await window.screenshot("02-switcher-filtered");
  await closeMenu(window);

  // Choosing it shows that specification.
  await window.press("p", { ctrl: true });
  await window.waitForSelector(".ps-menu-filter-field");
  await window.clickByName(OTHER_SPECIFICATION, { role: "menuitem" });
  await window.waitUntil("the recent specification to be shown", async () =>
    (await window.evaluate(`document.querySelector(".titlebar-crumb-specification")?.textContent ?? ""`)).includes(OTHER_SPECIFICATION),
  );
}
