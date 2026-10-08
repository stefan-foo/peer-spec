// The reader's toolbar: the location breadcrumb and Open in editor, at the default and maximized size.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";

export const name = "toolbar";
export const description = "read the breadcrumb and Open in editor of the reader toolbar";

/** The breadcrumb labels, which of them are cut off, and the room the flexible space still has. */
const breadcrumbLayout = `(() => {
  const labels = [...document.querySelectorAll(".breadcrumb .breadcrumb-label")];
  const space = document.querySelector(".toolbar-flexible-space");
  return {
    labels: labels.map((label) => label.textContent),
    truncated: labels.filter((label) => label.scrollWidth > label.clientWidth).map((label) => label.textContent),
    spare: space.getBoundingClientRect().width - parseFloat(getComputedStyle(space).minWidth),
  };
})()`;

/** The breadcrumb reads project › specification › document and cuts a label only without room. */
async function checkBreadcrumb(window) {
  const layout = await window.evaluate(breadcrumbLayout);
  const expected = [FIXTURE_PROJECT_NAME, FIXTURE_SPECIFICATION, "requirements.md"];
  if (JSON.stringify(layout.labels) !== JSON.stringify(expected)) {
    throw new StepFailure(`The breadcrumb reads ${layout.labels.join(" › ")}; expected ${expected.join(" › ")}.`);
  }
  if (layout.truncated.length > 0 && layout.spare > 1) {
    throw new StepFailure(`The breadcrumb cuts ${layout.truncated.join(", ")} although the toolbar has ${Math.round(layout.spare)}px to spare.`);
  }
  return layout;
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.waitUntil("Open in editor to be enabled", () =>
    window.evaluate(`document.querySelector('.toolbar-group-open button[aria-label="Open in editor"]')?.disabled === false`),
  );
  const normal = await checkBreadcrumb(window);
  console.log(`    default size: truncated [${normal.truncated.join(", ")}]`);
  await window.screenshot("01-toolbar");

  const width = await window.evaluate("innerWidth");
  await window.clickByName("Maximize", { role: "button" });
  await window.waitForName("Restore", { role: "button" });
  await window.waitUntil("the window to grow", async () => (await window.evaluate("innerWidth")) > width);
  const maximized = await checkBreadcrumb(window);
  console.log(`    maximized: truncated [${maximized.truncated.join(", ")}]`);
  await window.screenshot("02-toolbar-maximized");
  await window.clickByName("Restore", { role: "button" });
  await window.waitForName("Maximize", { role: "button" });
}
