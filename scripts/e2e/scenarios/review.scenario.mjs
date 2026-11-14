// Direct text edits are already on disk; review presents their before/after and Undo restores both.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit, selectReviewFile } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "review";
export const description = "direct text edits, before and after review, and Undo of both files";

export async function run(app) {
  const { window } = app;
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  const originals = new Map(["requirements.md", "design.md"].map(path => [path, readFileSync(join(folder, path), "utf8")]));
  await installFakeProvider(app, "Updated both documents.", {
    workspaceSteps: [...originals].map(([path, source]) => ({ write: { path, contents: source + "\n## Direct review fixture\n\nWritten directly.\n" } })),
  });
  await requestEdit(window, specification.id, "Update both documents.", "Direct text review");
  for (const [path, original] of originals) {
    if (readFileSync(join(folder, path), "utf8") === original) throw new StepFailure(path + " was not written directly.");
  }
  await openRequestThread(window, "Direct text review");
  await window.waitForText("2 files changed");
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector('dialog[open] [role="listbox"][aria-label="Changed files"]');
  await selectReviewFile(window, "requirements.md");
  await window.waitForSelector("dialog[open] .change-diff");
  await window.screenshot("01-text-changes");
  await window.clickByName("Before", { role: "radio" });
  const before = await window.evaluate('document.querySelector("dialog[open]").innerText');
  if (before.includes("Direct review fixture")) throw new StepFailure("Before contains the agent's new text.");
  await window.clickByName("After", { role: "radio" });
  await window.waitForText("Direct review fixture");
  await selectReviewFile(window, "design.md");
  await window.waitForSelector("dialog[open] .change-diff");
  await window.screenshot("02-second-file");
  await window.focusApplicationPage();
  await window.press("Escape");
  await window.waitUntil("review closed", () => window.evaluate('document.querySelector("dialog[open]") === null'));
  await window.click(`${PANEL_THREAD} .proposal-card button[title="Undo the changes this made"]:enabled`);
  await window.waitUntil("both original documents restored", () =>
    [...originals].every(([path, original]) => readFileSync(join(folder, path), "utf8") === original), { timeout: 30_000 });
  await window.waitForText("Undone");
  await window.screenshot("03-undone");
}
