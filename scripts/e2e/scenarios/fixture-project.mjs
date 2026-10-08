// Steps on the fixture project (`scripts/e2e/fixtures/reading-project`) that several scenarios share.

/** The name the scenarios give the fixture project in the sidebar. */
export const FIXTURE_PROJECT_NAME = "Reading fixture";
/** The fixture specification's title, from the first heading of its requirements. */
export const FIXTURE_SPECIFICATION = "E2E-001-reading-fixture";

/**
 * Adds the launched app's fixture project through the Add project dialog: the name, the folder
 * typed as an absolute path (the native folder dialog cannot be driven), Trust, then Add.
 */
export async function addFixtureProject(app) {
  const { window } = app;
  // The empty state appears once the catalog is read; a click before that can be lost.
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.clickByName("Add project…", { role: "button" });
  await window.waitForName("Add project", { role: "dialog" });
  await window.click(".add-project-dialog input[type=text]:not([placeholder])");
  await window.type(FIXTURE_PROJECT_NAME);
  await window.click('.add-project-dialog input[placeholder="Choose a folder"]');
  await window.type(app.projectDirectory);
  await window.clickByName("Trust", { role: "radio" });
  await window.clickByName("Add", { role: "button" });
  await window.waitForName(FIXTURE_PROJECT_NAME, { role: "treeitem", timeout: 30_000 });
  // The footer reads `Git…` until the first repository read lands (about 1–2 s), then the branch.
  await window.waitForName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button", timeout: 20_000 });
}

/** The reader's content surface: the sandboxed frame of the shared renderer. */
export const READER_FRAME = "iframe.content-surface-frame";

/**
 * Opens `document` (its file name in the project tree) of the fixture specification and waits
 * until the reader's content surface shows `heading`, its first heading.
 */
export async function openFixtureDocument(window, document, heading) {
  const specification = `[role=treeitem][aria-label=${JSON.stringify(FIXTURE_SPECIFICATION)}]`;
  // Selecting the specification expands it; a second click would collapse it again.
  const expanded = await window.evaluate(`document.querySelector(${JSON.stringify(specification)})?.getAttribute("aria-expanded") === "true"`);
  if (!expanded) await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.clickByName(document, { role: "treeitem" });
  await window.waitUntil(
    `the reader to show ${JSON.stringify(heading)}`,
    () => window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes(${JSON.stringify(heading)}) ?? false`),
    { timeout: 20_000 },
  );
}
