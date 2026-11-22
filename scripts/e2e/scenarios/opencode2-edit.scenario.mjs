// OpenCode 2.x requests a write outside the specification, then edits its requirements in place.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { beginEditRequest, fixtureSpecification } from "./agent-edit.mjs";
import { openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { installFakeOpenCode2 } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "opencode2-edit";
export const description =
  "deny an outside write in the discussion, review an OpenCode 2 edit applied to requirements.md, and undo it";

const ANSWER = "Updated the requirements over the HTTP server.";

export async function run(app) {
  await addFixtureProject(app);
  const specification = await fixtureSpecification(app.window);
  const requirements = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md");
  const outside = join(app.projectDirectory, "opencode-outside.md");
  const original = readFileSync(requirements);
  const changed = original.toString("utf8") + "\n## OpenCode 2 fixture\n\nWritten over the HTTP server.\n";
  const protectedText = "Existing content outside the specification.\n";
  writeFileSync(outside, protectedText, { flag: "wx" });
  const checkOutside = () => {
    if (readFileSync(outside, "utf8") !== protectedText) throw new StepFailure("The denied outside file changed.");
  };

  const edit = (path, text) => ({ tool: { name: "edit", input: { filePath: path } }, permission: { action: "edit", resources: [path] }, write: { path, text } });
  const requests = await installFakeOpenCode2(app, { turns: [[
    edit(outside, "Must not be written."),
    edit("requirements.md", changed),
    { text: ANSWER },
    { usage: { cost: 0, tokens: { input: 1200, output: 80, reasoning: 0, cache: { read: 0, write: 0 } } } },
  ]] });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await beginEditRequest(window, specification.id, "Update the requirements.", "OpenCode 2 edit");
  await openDiscussionRow(window, "OpenCode 2 edit");

  const card = `${PANEL_THREAD} .agent-approval`;
  await window.waitForSelector(`${card} button:enabled`, { timeout: 30_000 });
  await window.waitUntil("the approval card to identify the outside file", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(card)})?.textContent.includes("opencode-outside.md")`));
  checkOutside();
  await window.clickByName("Deny", { role: "button" });
  await transcriptShows(window, ANSWER);
  await window.waitForText("1 file changed");
  if (readFileSync(requirements, "utf8") !== changed) throw new StepFailure("The requested edit was not applied directly to requirements.md.");
  checkOutside();

  const replies = requests().filter((request) => request.path.endsWith("/reply")).map((request) => request.body.decision);
  if (JSON.stringify(replies) !== JSON.stringify(["reject", "once"])) {
    throw new StepFailure(`The fake OpenCode received the permission replies ${JSON.stringify(replies)}; expected reject, then once.`);
  }
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`01-change-card-${appearance.toLowerCase()}`);
  }
  await window.setAppearance("Light");
  await window.click(`${PANEL_THREAD} .proposal-card button[title="Undo the changes this made"]:enabled`);
  await window.waitUntil("Undo to restore the exact original requirements", () =>
    readFileSync(requirements).equals(original), { timeout: 30_000 });
  await window.waitForText("Undone");
  checkOutside();
}
