// Home: the start page and the sidebar's Home row, the composer without a To chip (SPEC-015 D6, SPEC-020 D1),
// Continue listing a recently read specification and opening its last document, and a reopened
// window going back to the specification and the document it last showed.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./conversation-steps.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  assertHomeTitleBar,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  selectedFileTab,
  titleBarContents,
} from "./fixture-project.mjs";

export const name = "home";
export const description =
  "recover a saved project draft on Home, read a specification's second document, find it under Continue, open it from there and keep it across a restart";

const HOME_ROW = "button.sidebar-home-row";
const homeSelected = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(HOME_ROW)})?.getAttribute("data-selected") === "true"`);
const homeShown = (window) => window.evaluate(`document.querySelector("main.home") !== null`);

/** The rows of Home's Continue list as `title caption` texts; empty while there is no such list. */
const continueRows = (window) =>
  window.evaluate(`(() => {
    const section = [...document.querySelectorAll("main.home .home-section")]
      .find((candidate) => candidate.querySelector("h2")?.firstChild?.textContent === "Continue");
    return section === undefined ? [] : [...section.querySelectorAll(".home-row-line")].map((row) => row.innerText.replace(/\\s+/g, " ").trim());
  })()`);

/** The first read fails at the IPC boundary; Retry must retrieve the actual saved draft from the host. */
async function recoverStartDraft(window) {
  const { project_id } = await fixtureSpecification(window);
  const draft = await invoke(window, "start_chat_draft", { owner: { Project: { project_id } }, draft_id: randomUUID() });
  const text = "Still here after retry";
  await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: "", body: text });

  await window.click("main.home .home-project-button");
  await window.waitForName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  await window.evaluate(`(() => {
    const original = window.fetch;
    window.fetch = function (input, init) {
      const url = String(input instanceof Request ? input.url : input);
      if (url !== "http://ipc.localhost/list_drafts") return original.call(this, input, init);
      window.fetch = original;
      return Promise.resolve(new Response(JSON.stringify({ code: "not_admitted", message: "Draft read temporarily busy" }), {
        headers: { "Content-Type": "application/json", "Tauri-Response": "error" },
      }));
    };
  })()`);
  await window.clickByName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  await window.waitForText("Draft read temporarily busy");
  await window.screenshot("01b-home-draft-open-failed");
  await window.clickByName("Retry", { role: "button" });
  await window.waitUntil("Retry to restore the saved project draft", () =>
    window.evaluate(`document.querySelector("main.home .home-start-composer textarea")?.value === ${JSON.stringify(text)}`),
  );
}

export async function run(app) {
  await addFixtureProject(app);
  // Nothing is selected after adding a project, and nothing was shown before: Home.
  await app.restart();
  let { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await window.waitForText("Nothing needs your attention");
  assertHomeTitleBar(await titleBarContents(window));
  await window.screenshot("01-home");
  if (!(await homeSelected(window))) throw new StepFailure("the sidebar's Home row is not selected on Home");
  // Home has the start composer with no project chosen in a fresh window (SPEC-014 D11) and no
  // To chip (everything typed there goes to the agent); with nothing waiting, running, shared or read there is no list at all.
  const start = await window.evaluate(`({
    composers: document.querySelectorAll("main.home .home-start-composer textarea").length,
    project: document.querySelector("main.home .home-project-button")?.textContent ?? null,
    recipients: document.querySelectorAll("main.home .home-start-composer .composer-to-chip").length,
    sections: document.querySelectorAll("main.home .home-section").length,
  })`);
  if (start.composers !== 1 || start.project !== "Choose project" || start.recipients !== 0 || start.sections !== 0) {
    throw new StepFailure(`Home shows ${JSON.stringify(start)}; expected one start composer with "Choose project", no To chip and no list`);
  }
  const cut = await window.truncatedTexts(".home-title, .sidebar-home-row");
  if (cut.length > 0) throw new StepFailure(`Home truncates: ${cut.join(", ")}`);

  await recoverStartDraft(window);

  // Show a specification: Home leaves, and the Home row is no longer selected. Projects are
  // expanded unless collapsed (REQ-087.5).
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("Home to give way to the specification", async () => !(await homeShown(window)));
  if (await homeSelected(window)) throw new StepFailure("the Home row stays selected beside a specification");

  // Reading its second document makes it the specification's last one.
  await window.clickByName("Design", { role: "tab" });
  await window.waitUntil("the Design tab to be selected", async () => (await selectedFileTab(window)) === "Design");

  // Home lists the specification under Continue with that document, and opens it from there.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home");
  await window.waitUntil("Continue to list the specification with its last document", async () =>
    (await continueRows(window)).some((row) => row.includes(FIXTURE_SPECIFICATION) && row.includes("design.md")),
  );
  await window.screenshot("02-home-continue");
  await window.clickByName(`${FIXTURE_SPECIFICATION}, design.md · ${FIXTURE_PROJECT_NAME}`, { role: "button" });
  await window.waitUntil("Home to give way to the document", async () => !(await homeShown(window)));
  await window.waitUntil("the Design tab to be selected", async () => (await selectedFileTab(window)) === "Design");

  // A reopened window returns to the specification and the document it last showed, not to Home.
  await app.restart();
  ({ window } = app);
  await window.waitForSelector(HOME_ROW, { timeout: 20_000 });
  // The catalog is read first; Home shows until the window has restored its specification.
  await window.waitUntil(
    "the reopened window to leave Home for its last specification",
    async () => !(await homeSelected(window)),
    { timeout: 20_000 },
  );
  if (await homeShown(window)) throw new StepFailure("the reopened window shows Home instead of its last specification");
  // The restored specification is not hidden in a collapsed project.
  await window.waitForName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the reopened window to show the document it was left at", async () => (await selectedFileTab(window)) === "Design", {
    timeout: 20_000,
  });
  await window.screenshot("03-reopened-on-document");

  // The Home row clears the selection; the recent specification is still listed.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home");
  if (!(await homeSelected(window))) throw new StepFailure("the Home row is not selected after choosing it");
  await window.waitUntil("Continue to list the specification after the restart", async () =>
    (await continueRows(window)).some((row) => row.includes(FIXTURE_SPECIFICATION) && row.includes("design.md")),
  );
  await window.screenshot("04-home-again");
}
