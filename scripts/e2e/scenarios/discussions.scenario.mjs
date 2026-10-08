// The unified discussion list of the fixture specification in the Discussions pane.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";

export const name = "discussions";
export const description = "open the Discussions pane on the fixture specification";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.clickByName("Discussions", { role: "button" });
  await window.waitForSelector('section.discussions[aria-label="Discussions"] .discussion-list');
  await window.waitUntil("the toolbar's Discussions toggle to be pressed", () =>
    window.evaluate(`document.querySelector('.toolbar-group-panels button[aria-pressed]')?.getAttribute("aria-pressed") === "true"`),
  );
  // The fixture has no discussions: the list says so instead of staying blank.
  await window.waitForSelector(".discussion-list-empty");
  const cut = await window.truncatedTexts(".discussion-list-title, .discussion-list-empty, .discussion-list-footer *");
  if (cut.length > 0) throw new StepFailure(`The discussion list truncates: ${cut.join(", ")}`);
  await window.screenshot("01-discussions");
}
