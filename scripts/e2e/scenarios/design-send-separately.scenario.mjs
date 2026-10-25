// SPEC-024 T2.5 (SCN-576 first part, D52): a design draft holding places of two specifications is refused at send
// with "Send these separately"; nothing is posted and the draft stays. The draft is written through the host's
// command (the interface keeps one design per draft), then shown and sent from the tray.

import { cpSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION } from "./fixture-project.mjs";
import { SELECT, TRAY, enterDesignMode, installSelectFixture, openDesign, trayChips } from "./design-steps.mjs";

export const name = "design-send-separately";
export const description = "places of two specifications in one design draft are refused at send with “Send these separately”";

const OTHER = "E2E-002-other";

async function placeOn(window, specificationId) {
  const snapshot = await invoke(window, "read_document", { specification_id: specificationId, relative_path: SELECT });
  const index = snapshot.source.indexOf('<button id="pay"');
  const offset = Buffer.byteLength(snapshot.source.slice(0, index));
  return {
    target: { Element: { offset, stand_in: null } },
    specification_id: specificationId,
    screen_path: SELECT,
    screen_node: null,
    source_revision: snapshot.revision,
    words: "Make it primary",
    details: { bounds: null, viewport: { width: 800, height: 600, name: null }, styles: {}, role: "button", name: "Pay" },
  };
}

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  const other = join(app.projectDirectory, ".specs", OTHER);
  mkdirSync(other, { recursive: true });
  writeFileSync(join(other, "requirements.md"), "# Other\n\nA second specification with a design.\n");
  cpSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs"), join(other, "designs"), { recursive: true });
  await addFixtureProject(app);
  await installFakeProvider(app, "Noted.");
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specifications = catalog.projects.flatMap((project) => project.specifications);
  const first = specifications.find((specification) => specification.relative_path.endsWith(FIXTURE_SPECIFICATION));
  const second = specifications.find((specification) => specification.relative_path.endsWith(OTHER));
  if (first === undefined || second === undefined) throw new StepFailure("A fixture specification is not in the catalog.");
  await invoke(window, "save_design_draft", {
    specification_id: first.id,
    relative_path: SELECT,
    expected_revision: null,
    draft: {
      body: "",
      preferences: { to: { kind: "own_agent" }, model: null },
      visibility: "Everyone",
      viewport: { width: 800, height: 600, name: null },
      look_again: true,
      places: [await placeOn(window, first.id), await placeOn(window, second.id)],
    },
  });
  await openDesign(window, SELECT);
  await enterDesignMode(window);
  await window.waitUntil("the tray with two places", async () => (await trayChips(window)).length === 2, { timeout: 15_000 });
  await window.screenshot("01-tray");
  await window.clickByName("Send to agent", { role: "button" });
  await window.waitUntil("the refusal", () => window.evaluate(`document.querySelector(${JSON.stringify(TRAY)})?.textContent.includes("Send these separately") ?? false`), { timeout: 15_000 });
  if ((await trayChips(window)).length !== 2) throw new StepFailure("The refused send changed the draft.");
  await window.screenshot("02-refused");
}
