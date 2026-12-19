// Mixed projects keep feature, proposed, current and archived files separate in the real reader.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { StepFailure } from "../window.mjs";
import { chooseDocument, openDocumentsPopover, searchDocuments } from "./documents-steps.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, FIXTURE_SPECIFICATION, READER_FRAME, selectedFileTab } from "./fixture-project.mjs";

export const name = "spec-layouts";
export const description = "open Spec Kit, OpenSpec and PeerSpec files side by side using the default locations";

async function shows(window, heading) {
  await window.waitUntil("the reader to show " + heading, () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes(${JSON.stringify(heading)}) ?? false`),
    { timeout: 20_000 });
}

export async function run(app) {
  const { window } = app;
  for (const [path, heading] of [
    ["specs/001-login/spec.md", "Login feature"],
    ["specs/001-login/plan.md", "Login plan"],
    ["specs/001-login/tasks.md", "Login tasks"],
    ["specs/001-login/checklists/requirements.md", "Login checklist"],
    ["specs/002-search/spec.md", "Search feature"],
    ["openspec/specs/login/spec.md", "Current login"],
    ["openspec/changes/login/proposal.md", "Proposed login"],
    ["openspec/changes/login/design.md", "Login design"],
    ["openspec/changes/login/tasks.md", "Change tasks"],
    ["openspec/changes/login/specs/auth/spec.md", "Authentication delta"],
    ["openspec/changes/login/specs/billing/spec.md", "Billing delta"],
    ["openspec/changes/archive/2026-01-01-first/proposal.md", "Past proposal"],
  ]) {
    const file = join(app.projectDirectory, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, "# " + heading + "\n");
  }

  await addFixtureProject(app);
  await window.clickByName("Show 1 more", { role: "treeitem" });
  const open = (title) => window.clickByName(title, { role: "treeitem" });
  await open("001-login");
  await shows(window, "Login feature");
  await window.clickByName("Plan", { role: "tab" });
  await shows(window, "Login plan");
  await window.screenshot("01-feature");
  await chooseDocument(window, "checklists/requirements.md");
  await shows(window, "Login checklist");
  await open("002-search");
  await shows(window, "Search feature");

  await open("login · Current");
  await shows(window, "Current login");
  await open("login · Change");
  await shows(window, "Proposed login");
  await openDocumentsPopover(window);
  await window.click('.documents-popover [title="specs"]');
  await window.waitForText("billing/spec.md");
  await window.screenshot("02-change");
  await window.click('.documents-popover [title="specs/billing/spec.md"]');
  await shows(window, "Billing delta");
  await openDocumentsPopover(window);
  const hits = await searchDocuments(window, "spec.md");
  if (hits.map((hit) => hit.folder).sort().join() !== "specs/auth,specs/billing") {
    throw new StepFailure("Ambiguous spec.md results " + JSON.stringify(hits));
  }
  await window.press("Enter");
  await shows(window, "Authentication delta");
  await window.clickByName("Projects", { role: "button" });
  await window.clickByName("Files", { role: "menuitemradio" });
  await window.waitForSelector('.tree-row-document[title="specs/billing/spec.md"]');
  await window.screenshot("03-files");
  await window.click('.tree-row-document[title="specs/billing/spec.md"]');
  await shows(window, "Billing delta");

  const theme = await window.evaluate("document.documentElement.dataset.theme");
  try {
    await window.emulateViewport(960, 700);
    await window.evaluate('document.documentElement.dataset.theme = "light"');
    await window.screenshot("04-narrow");
    if (await window.evaluate(`[...document.querySelectorAll('.file-strip [role="tab"]')].some(tab =>
      tab.getBoundingClientRect().right > document.querySelector('.file-strip').getBoundingClientRect().right + 0.5)`)) {
      throw new StepFailure("A document tab is clipped");
    }
  } finally {
    await window.emulateViewport(null);
    await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
  }
  await window.clickByName("Files", { role: "button" });
  await window.clickByName("Projects", { role: "menuitemradio" });
  await open("archive · OpenSpec");
  await shows(window, "Past proposal");
  await open("login · Change");
  await shows(window, "Billing delta");
  await open(FIXTURE_SPECIFICATION);
  await window.waitUntil("the original design tab", async () => (await selectedFileTab(window)) === "Design");

  await window.click(".catalog-tree .tree-row-project");
  await window.click(`button[aria-label="Actions for ${FIXTURE_PROJECT_NAME}"]`);
  await window.clickByName("Specification locations…", { role: "menuitem" });
  await window.clickByName("Remove openspec/specs", { role: "button" });
  await window.clickByName("Add location", { role: "button" });
  await window.type("docs/features");
  await window.clickByName("OpenSpec", { role: "button" });
  const roots = await window.evaluate(`[...document.querySelectorAll('.location-field input')].map(input => input.value)`);
  if (roots.join() !== ".specs,specs,openspec/changes,docs/features,openspec/specs") {
    throw new StepFailure("Unexpected specification locations " + JSON.stringify(roots));
  }
  await window.screenshot("05-locations");
  await window.clickByName("Cancel", { role: "button" });
}
