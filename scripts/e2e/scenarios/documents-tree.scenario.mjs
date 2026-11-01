// The Documents pop-up's folder tree, the variant switch between sibling folders and the navigator's Files view.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { chooseDocument, closeDocumentsPopover, listedDocuments, openDocumentsPopover } from "./documents-steps.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";

export const name = "documents-tree";
export const description = "the Documents pop-up's tree with the shown file's folders open, the variant switch between sibling proposal folders, and the navigator's Files view with its filter";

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

const VARIANTS = '[role="radiogroup"][aria-label="Same file in sibling folders"]';
const FILES_TREE = '[role="tree"][aria-label="Files"]';

export async function run(app) {
  const { window } = app;
  addProposals(app);
  await addFixtureProject(app);
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  check(
    await window.evaluate(`document.querySelector(${JSON.stringify(VARIANTS)}) === null`),
    "The variant switch is shown for a top-level document.",
  );

  // A proposal page: the switch offers its siblings by the first word of their folders.
  await chooseDocument(window, "proposals/p1-ispitni-list/page.md");
  await window.waitForSelector(VARIANTS);
  const segments = await window.evaluate(`[...document.querySelectorAll('${VARIANTS} [role="radio"]')].map((radio) => ({
    label: radio.textContent,
    name: radio.getAttribute("aria-label"),
    checked: radio.getAttribute("aria-checked") === "true",
  }))`);
  check(
    JSON.stringify(segments) ===
      JSON.stringify([
        { label: "p1", name: "p1-ispitni-list", checked: true },
        { label: "p2", name: "p2-jednopolna-sema", checked: false },
        { label: "p3", name: "p3-pogon", checked: false },
      ]),
    `The variant switch offers ${JSON.stringify(segments)}.`,
  );
  await window.screenshot("01-variant-switch");
  await window.evaluate(`document.querySelector('${VARIANTS} [aria-label="p2-jednopolna-sema"]').click()`);
  await window.waitUntil("the second proposal's page to be shown", async () =>
    (await selectedFileTab(window))?.includes("proposals/p2-jednopolna-sema/page.md"),
  );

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
  await window.screenshot("02-documents-tree");
  await closeDocumentsPopover(window);

  // The navigator's Files view: chosen from the heading's menu, it shows the same tree.
  await window.clickByName("Projects", { role: "button" });
  await window.clickByName("Files", { role: "menuitemradio" });
  await window.waitForSelector(FILES_TREE);
  const files = await window.evaluate(`[...document.querySelectorAll('${FILES_TREE} .document-tree-row')].map((row) => ({
    path: row.title,
    shown: row.getAttribute("aria-current") === "page",
  }))`);
  check(
    files.find((row) => row.shown)?.path === "proposals/p2-jednopolna-sema/page.md",
    `The Files view lists ${files.map((row) => row.path).join(" · ")} without the shown file marked.`,
  );
  check(
    await window.evaluate(`document.querySelector('.projects-sidebar [aria-label="Search projects and specifications"]') === null`),
    "The Files view still offers the project search.",
  );
  await window.screenshot("03-files-view");
  await window.evaluate(`document.querySelector('${FILES_TREE} .document-tree-row[title="requirements.md"]').click()`);
  await window.waitUntil("requirements.md to be shown from the Files view", async () => (await selectedFileTab(window)) === "Requirements");

  // Its filter lists the matching files; Escape brings the tree back.
  await window.click('input[aria-label="Filter files"]');
  await window.type("page");
  await window.waitUntil("the filter's matches", () =>
    window.evaluate(`document.querySelectorAll('[role="listbox"][aria-label="Matching files"] [role="option"]').length === 3`),
  );
  await window.screenshot("04-files-filter");
  await window.press("Escape");
  await window.waitForSelector(FILES_TREE);

  // Back to the projects.
  await window.clickByName("Files", { role: "button" });
  await window.clickByName("Projects", { role: "menuitemradio" });
  await window.waitUntil("the project tree", () => window.evaluate(`document.querySelector(".catalog-tree") !== null`));
}
