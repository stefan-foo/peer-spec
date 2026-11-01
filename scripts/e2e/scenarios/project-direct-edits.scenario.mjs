// Root-chat file operations use the selected disposable project directly, without creation review.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "project-direct-edits";
export const description =
  "create a specification directly from root chat, use its folder name despite a different requirements heading, preserve root chat and /ask behavior, then delete that specification and a project folder";

const START = ".home-start-composer";
const THREAD = "section.home-project-thread";
const FRAME = `${THREAD} iframe.content-surface-frame`;
const FOLDER = "E2E-direct-project-folder";
const CREATED = "Created the direct project fixture.";
const DELETED = "Deleted the direct project fixture.";

const catalog = (window) => invoke(window, "catalog_view", {
  sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
  query: "", visibility: "Complete",
});

async function send(window, selector, text) {
  await window.click(`${selector} textarea`);
  await window.type(text);
  await window.press("Enter");
}

async function reply(window, text) {
  await window.waitUntil(`the root discussion to show ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(FRAME, `document.body.innerText.includes(${JSON.stringify(text)})`),
    { timeout: 60_000 });
}

async function assertRootThread(window) {
  const state = await window.evaluate(`({
    label: document.querySelector(${JSON.stringify(THREAD)})?.getAttribute("aria-label") ?? null,
    rootThread: document.querySelector(${JSON.stringify(THREAD)}) !== null,
    creationCards: document.querySelectorAll(".creation-card").length,
  })`);
  if (state.label !== `Discussion in ${FIXTURE_PROJECT_NAME}` || !state.rootThread || state.creationCards !== 0) {
    throw new StepFailure(`The project operation changed root navigation or created a review card: ${JSON.stringify(state)}`);
  }
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const project = (await catalog(window)).projects[0];
  const root = project.roots[0];
  const relative = `${root}/${FOLDER}`;
  const destination = join(app.projectDirectory, root, FOLDER);
  const obsolete = join(app.projectDirectory, "direct-obsolete");
  const requirements = "# This heading must not name the specification\nCreated directly.\n";
  await installFakeProvider(app, "No operation was requested.", { answers: [
    { contains: "Create the direct project fixture", finalText: CREATED, workspaceSteps: [
      { write: { path: `${relative}/requirements.md`, contents: requirements } },
      { write: { path: `${relative}/design.md`, contents: "# Design\n" } },
      { write: { path: "direct-obsolete/nested/file.txt", contents: "Remove this folder.\n" } },
    ] },
    { contains: "Inspect the direct project fixture", finalText: "The fixture is ready." },
    { contains: "Delete the direct project fixture", finalText: DELETED, workspaceSteps: [
      { delete: relative },
      { delete: "direct-obsolete" },
    ] },
  ] });

  await send(window, START, "Create the direct project fixture");
  await window.waitForSelector(THREAD, { timeout: 20_000 });
  await reply(window, CREATED);
  await window.waitForName(FOLDER, { role: "treeitem", timeout: 30_000 });
  if (readFileSync(join(destination, "requirements.md"), "utf8") !== requirements) {
    throw new StepFailure("Root chat did not write the requested canonical requirements bytes.");
  }
  await assertRootThread(window);
  await window.screenshot("01-created-directly");

  await send(window, `${THREAD} .composer`, "/ask Inspect the direct project fixture");
  await reply(window, "The fixture is ready.");
  if (readFileSync(join(destination, "requirements.md"), "utf8") !== requirements || !existsSync(obsolete)) {
    throw new StepFailure("The answer-only turn changed the project fixture.");
  }
  await assertRootThread(window);

  await send(window, `${THREAD} .composer`, "Delete the direct project fixture");
  await reply(window, DELETED);
  await window.waitUntil("the requested folders to be deleted", () => !existsSync(destination) && !existsSync(obsolete));
  await window.waitUntil("normal discovery to mark the deleted specification unavailable", async () => {
    const snapshot = await catalog(window);
    return snapshot.projects[0].specifications.some((spec) => spec.title === FOLDER && !spec.available);
  }, { timeout: 30_000 });
  await assertRootThread(window);
  await reply(window, CREATED);
  await window.screenshot("02-deleted-from-root-chat");
}
