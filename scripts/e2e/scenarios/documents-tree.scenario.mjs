// The Documents pop-up's folder tree and the navigator's Files view.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { chooseDocument, closeDocumentsPopover, listedDocuments, openDocumentsPopover } from "./documents-steps.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";

export const name = "documents-tree";
export const description = "the Documents pop-up's tree with the shown file's folders open, and the navigator's Files view with specifications as folders";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

/** Three proposals with the same page in each, and a shared folder without it. */
function addProposals(app) {
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "proposals");
  for (const [proposal, title] of [
    ["p1-ispitni-list", "First"],
    ["p2-jednopolna-sema", "Second"],
    ["p3-pogon", "Third"],
  ]) {
    mkdirSync(join(folder, proposal), { recursive: true });
    writeFileSync(join(folder, proposal, "page.md"), `# ${title} proposal\n\nThe ${title.toLowerCase()} page.\n`);
  }
  mkdirSync(join(folder, "shared"), { recursive: true });
  writeFileSync(join(folder, "shared", "notes.md"), "# Shared notes\n");
}

const DOCUMENT_ROW = ".catalog-tree .tree-row-document";
const SPECIFICATION_CARET = ".catalog-tree .tree-row-specification .tree-caret";

/** The relative paths of the file and folder rows the navigator shows. */
const documentRows = (window) => window.evaluate(`[...document.querySelectorAll('${DOCUMENT_ROW}')].map((row) => row.title)`);

/** The relative path of the selected file row, if any. */
const selectedDocumentRow = (window) =>
  window.evaluate(`document.querySelector('.catalog-tree [aria-selected="true"] > .tree-row-document')?.title ?? null`);

/** Whether the fixture specification's row is expanded (`null` without a caret). */
const specificationExpanded = (window) =>
  window.evaluate(`(() => {
    const item = document.querySelector('.catalog-tree .tree-row-specification')?.parentElement;
    const expanded = item?.getAttribute("aria-expanded");
    return expanded === undefined || expanded === null ? null : expanded === "true";
  })()`);

export async function run(app) {
  const { window } = app;
  addProposals(app);
  await addFixtureProject(app);
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  await chooseDocument(window, "proposals/p2-jednopolna-sema/page.md");

  // The pop-up opens on the tree with the shown file's folders open and the others closed.
  await openDocumentsPopover(window);
  const listed = (await listedDocuments(window)).filter((row) => !row.recent);
  const folder = (path) => listed.find((row) => row.path === path);
  check(folder("proposals")?.expanded === true, "The proposals folder holding the shown file is closed.");
  check(folder("proposals/p2-jednopolna-sema")?.expanded === true, "The shown proposal's folder is closed.");
  check(folder("proposals/p1-ispitni-list")?.expanded === false, "A proposal folder without the shown file is open.");
  check(
    listed.find((row) => row.shown)?.path === "proposals/p2-jednopolna-sema/page.md",
    `The pop-up marks ${JSON.stringify(listed.find((row) => row.shown)?.path)} as shown.`,
  );
  await window.screenshot("01-documents-tree");
  await closeDocumentsPopover(window);

  // The navigator's Files view: chosen from the heading's menu, the project tree with the shown
  // specification expanded over its files and the shown file's row selected.
  await window.clickByName("Projects", { role: "button" });
  await window.clickByName("Files", { role: "menuitemradio" });
  await window.waitUntil("the shown file's row", async () => (await selectedDocumentRow(window)) === "proposals/p2-jednopolna-sema/page.md");
  check((await specificationExpanded(window)) === true, "The shown specification is not expanded in the Files view.");
  check(
    await window.evaluate(`document.querySelector('.projects-sidebar [aria-label="Search projects and specifications"]') !== null`),
    "The Files view lost the project search.",
  );
  await window.screenshot("02-files-view");

  // A file row opens that document.
  await window.click(`${DOCUMENT_ROW}[title="requirements.md"]`);
  await window.waitUntil("requirements.md to be shown from the Files view", async () => (await selectedFileTab(window)) === "Requirements");

  // The caret collapses and expands the specification without opening another document.
  await window.click(SPECIFICATION_CARET);
  await window.waitUntil("the specification to collapse", async () => (await specificationExpanded(window)) === false);
  check((await documentRows(window)).length === 0, "A collapsed specification still lists files.");
  await window.click(SPECIFICATION_CARET);
  await window.waitUntil("the specification to expand", async () => (await specificationExpanded(window)) === true);
  check((await selectedFileTab(window)) === "Requirements", "Expanding the specification opened another document.");

  // A folder row opens and closes on a click.
  await window.click(`${DOCUMENT_ROW}[title="proposals/p1-ispitni-list"]`);
  await window.waitUntil("the proposal folder to open", async () => (await documentRows(window)).includes("proposals/p1-ispitni-list/page.md"));
  await window.screenshot("03-files-folders");

  // Back to the projects.
  await window.clickByName("Files", { role: "button" });
  await window.clickByName("Projects", { role: "menuitemradio" });
  await window.waitUntil("the project tree without files", async () => (await documentRows(window)).length === 0);
}
