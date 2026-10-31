// /design in a project's root chat creates a specification with its designs directly in the project.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject } from "./fixture-project.mjs";

export const name = "project-design";
export const description =
  "the project start composer offers /design, keeps it in the message and sends the guide that creates a specification; the agent's new specification with its screen appears in the navigator";

const START = ".home-start-composer";
const THREAD = "section.home-project-thread";
const FRAME = `${THREAD} iframe.content-surface-frame`;
const FOLDER = "E2E-designed-checkout";
const SCREEN = "<!doctype html><html><head><style>:root{--space:16px}</style></head><body><h1 id=\"title\">Checkout</h1></body></html>\n";
const DONE = "Created the checkout specification with its screen.";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

/** The `additionalContext` of every `turn/start` the fake received. */
function turnContexts(requests) {
  if (!existsSync(requests)) return [];
  return readFileSync(requests, "utf8")
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line))
    .filter((request) => request.method === "turn/start")
    .map((request) => request.params.additionalContext ?? {});
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const project = (await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
    query: "", visibility: "Complete",
  })).projects[0];
  const relative = `${project.roots[0]}/${FOLDER}`;
  const destination = join(app.projectDirectory, project.roots[0], FOLDER);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, DONE, {
    requests,
    workspaceSteps: [
      { write: { path: `${relative}/requirements.md`, contents: "# Checkout\n" } },
      { write: { path: `${relative}/design.md`, contents: "# Design\n\nSee designs/checkout.html.\n" } },
      { write: { path: `${relative}/designs/checkout.html`, contents: SCREEN } },
    ],
  });

  await window.click(`${START} textarea`);
  await window.type("/des");
  await window.waitUntil("the built-in design command in the project composer", () =>
    window.evaluate(`document.querySelector('.skill-popup-name')?.textContent === '/design'`));
  await window.screenshot("01-command");
  await window.press("Enter");
  await window.waitUntil("the selected command to stay in the field", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${START} textarea`)})?.value === '/design '`));
  await window.type("A checkout flow");
  await window.press("Enter");
  await window.waitForSelector(THREAD, { timeout: 20_000 });
  await window.waitUntil("the command in the root chat", () =>
    window.evaluateInFrame(FRAME, `document.body.innerText.includes("/design A checkout flow")`), { timeout: 30_000 });

  const contexts = await window.waitUntil("the agent's turn", () => {
    const found = turnContexts(requests);
    return found.length >= 1 ? found : null;
  }, { timeout: 60_000 });
  const guide = contexts[0].peerspec_design_guide;
  check(guide?.kind === "application", `The turn holds no design guide: ${JSON.stringify(Object.keys(contexts[0]))}.`);
  check(guide.value.includes("create a new specification") && guide.value.includes("JSON Canvas 1.0"),
    "The project turn's guide does not ask for a specification with its designs.");

  await window.waitUntil("the agent's reply", () =>
    window.evaluateInFrame(FRAME, `document.body.innerText.includes(${JSON.stringify(DONE)})`), { timeout: 60_000 });
  await window.waitForName(FOLDER, { role: "treeitem", timeout: 30_000 });
  check(readFileSync(join(destination, "designs", "checkout.html"), "utf8") === SCREEN,
    "The new specification does not hold the agent's screen.");
  await window.screenshot("02-specification-created");
}
