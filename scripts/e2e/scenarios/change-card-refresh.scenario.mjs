// Guarded Undo replaces the former normal-discussion Refresh/Accept lifecycle.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "change-card-refresh";
export const description = "an agent change's Undo asks before overwriting later edits; Keep it and Restore it preserve exact source";

export async function run(app) {
  const { window } = app;
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  const file = join(folder, "requirements.md");
  const added = join(folder, "notes.md");
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  const original = readFileSync(file, "utf8");
  await installFakeProvider(app, "Updated the document and added notes.", {
    workspaceSteps: [
      { write: { path: "requirements.md", contents: original + "\n## Agent changes\n" } },
      { write: { path: "notes.md", contents: "# Agent notes\n" } },
    ],
  });
  const mine = original + "\n## My later edits\n";
  for (const [title, choice] of [["Keep my edits", "Keep it"], ["Restore checkpoint", "Restore it"]]) {
    const { runId } = await requestEdit(window, specification.id, "Update the document and add notes.", title);
    await window.waitUntil("the turn change to be recorded", async () =>
      (await invoke(window, "agent_run_proposal", { run_id: runId }))?.status === "Accepted", { timeout: 30_000 });
    await openRequestThread(window, title);
    await window.waitForText("2 files changed");
    const later = choice === "Keep it" ? mine : mine + "\nStill newer.\n";
    writeFileSync(file, later);
    await window.click(`${PANEL_THREAD} .proposal-card button[title="Undo the changes this made"]:enabled`);
    await window.waitForName("Restore this file too?", { role: "dialog" });
    if (readFileSync(file, "utf8") !== later || !existsSync(added)) {
      throw new StepFailure("Undo changed files before the person's decision.");
    }
    await window.screenshot(choice === "Keep it" ? "01-keep-mine-question" : "03-restore-question");
    await window.clickByName(choice, { role: "button" });
    await window.waitUntil("the selected Undo completed", () =>
      !existsSync(added) && readFileSync(file, "utf8") === mine, { timeout: 30_000 });
    if (choice === "Restore it") await window.waitForText("Undone");
    await window.screenshot(choice === "Keep it" ? "02-kept" : "04-restored");
  }
}
