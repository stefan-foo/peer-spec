// Launch, add the fixture project, open a specification document in the reader.

import { addFixtureProject, openFixtureDocument, READER_FRAME, selectedFileTab } from "./fixture-project.mjs";

export const name = "reader";
export const description = "add the fixture project and read its requirements";

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.screenshot("01-empty");
  await addFixtureProject(app);
  await window.screenshot("02-project-added");
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const tableRows = await window.evaluateInFrame(READER_FRAME, "document.querySelectorAll('table tr').length");
  if (tableRows !== 4) throw new Error(`The reader shows ${tableRows} table rows; the fixture has 4.`);
  await window.waitUntil("the file strip to select Requirements", async () => (await selectedFileTab(window)) === "Requirements");
  await window.screenshot("03-requirements");
  await openFixtureDocument(window, "design.md", "E2E-001 Design");
  await window.waitUntil("the file strip to select Design", async () => (await selectedFileTab(window)) === "Design");
  await window.waitUntil("the Mermaid diagram to render", () => window.evaluateInFrame(READER_FRAME, "document.querySelector('svg') !== null"), {
    timeout: 20_000,
  });
  await window.screenshot("04-design");
}
