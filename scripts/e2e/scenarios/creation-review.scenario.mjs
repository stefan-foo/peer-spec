// Creation review (SPEC-014 T8): an Agent turn in a project discussion proposes a new
// specification through the scripted fake provider; the review shows its files and destination,
// re-checks an edited folder, and Create specification writes it and moves the discussion.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  PANEL_LIST,
  PANEL_THREAD,
  READER_FRAME,
  selectedFileTab,
  sendButton,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "creation-review";
export const description =
  "propose a specification from a project discussion's Agent turn (fake provider), reject the first proposal (nothing written, read-only afterwards) and ask again in the same discussion, review another's files rendered and as source, see a folder conflict re-checked by the core, create it, and land on its requirements with the moved discussion first";

const START = ".home-start-composer";
const THREAD = "section.home-project-thread";
const CARD = ".creation-card";
const DIALOG = "dialog.creation-review";
const PREVIEW = `${DIALOG} .destination-preview`;
const FOLDER_INPUT = `${DIALOG} .creation-destination input[type=text]`;
const CREATE = `${DIALOG} .proposal-review-footer button[data-variant="prominent"]`;
const PROJECT_ROW = `[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`;
const FOLLOW_UP = "Propose it again, the same way";
const REQUEST = "Propose a specification for exporting reviews";
const FOLDER = "E2E-002-exports";
const EXISTING = "E2E-001-reading-fixture";

/** The proposed files, exactly as the agent writes them into its new-specification folder. */
const FILES = [
  { relative_path: "requirements.md", source: "# Exports\n\n## Requirements\n\n- Export a review as Markdown.\n" },
  { relative_path: "design.md", source: "# E2E-002 Design\n\nOne exporter per format.\n" },
  { relative_path: "adrs/ADR-001-format.md", source: "# ADR-001 Markdown first\n\nMarkdown is the first format.\n" },
];

/** Chooses the Light or Dark appearance in Settings > General, as the appearance scenario does. */
async function appearance(window, choice) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(choice, { role: "radio" });
  const theme = choice.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

const previewText = (window) => window.evaluate(`document.querySelector(${JSON.stringify(PREVIEW)})?.innerText ?? ""`);
const createEnabled = (window) => window.evaluate(`document.querySelector(${JSON.stringify(CREATE)})?.disabled === false`);

/** Replaces the folder field's text and waits for the core's answer to it. */
async function typeFolder(window, folder) {
  await window.click(FOLDER_INPUT);
  await window.press("a", { ctrl: true });
  await window.type(folder);
  await window.waitUntil(`the destination check for ${folder}`, async () => {
    const text = await previewText(window);
    return text.includes(folder) && !text.includes("Checking destination…");
  });
}

/** Opens the review from the thread's card and waits for the proposed files and the plan. */
async function openReview(window) {
  // The transcript frame may still be resizing (the work steps were just toggled), which moves the card
  // after the click's stillness check; the click is repeated until the dialog opens.
  for (let attempt = 0; ; attempt += 1) {
    await window.click(`${THREAD} ${CARD}[data-status="Pending"] button`);
    try {
      await window.waitForSelector(DIALOG, { timeout: 4_000 });
      break;
    } catch (error) {
      if (attempt >= 3) throw error;
    }
  }
  await window.waitUntil("the proposed requirements to render", () =>
    window.evaluateInFrame(`${DIALOG} iframe.content-surface-frame`, `document.body.innerText.includes("Export a review as Markdown.")`),
  );
  await window.waitUntil("the proposed destination", async () => (await previewText(window)).includes(FOLDER));
}

/** From the project's page, its start composer (everything typed there goes to the agent) posts `request` and starts the turn. */
async function askForSpecification(window, request, onWorking = null) {
  await window.waitForSelector(`main.home[aria-label=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`);
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${START} .composer-to-chip`)}) !== null`)) {
    throw new StepFailure("The project's start composer offers a To chip.");
  }
  await window.click(`${START} textarea`);
  await window.type(request);
  await window.waitUntil("Send to be available", async () => (await sendButton(window, START))?.disabled === false, { timeout: 30_000 });
  await window.press("Enter");
  await window.waitForSelector(THREAD, { timeout: 20_000 });
  if (onWorking !== null) await onWorking();
  await waitForPendingCard(window);
}

/** Waits for a Pending card of the open thread that counts its files. */
async function waitForPendingCard(window) {
  await window.waitForSelector(`${THREAD} ${CARD}[data-status="Pending"]`, { timeout: 60_000 });
  await window.waitUntil("the card to count the proposed files", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(`${THREAD} ${CARD}[data-status="Pending"]`)}).innerText`)).includes("3 files"));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete",
  });
  const root = catalog.projects[0]?.roots[0];
  if (root === undefined) throw new Error("The fixture project has no specification location.");
  const releaseFile = join(app.runDirectory, "release-work-steps");
  // The agent proposes a specification by writing its files to <new-specification folder>/<root>/<folder>/
  // (the third runtime workspace root) on every thread start or resume; the answer's first line is the rationale.
  const threadSteps = FILES.map((file) => ({ write: {
    path: "${/params/runtimeWorkspaceRoots/2}/" + root + "/" + FOLDER + "/" + file.relative_path, contents: file.source,
  } }));
  await installFakeProvider(app, "Reviews need an export format before sharing.\n\nI propose an exports specification.", {workSteps: true, releaseFile, threadSteps});

  const destination = join(app.projectDirectory, root, FOLDER);

  // Adding a project shows its page. The first proposal is rejected: nothing is written, the
  // card stays as read-only history and the review offers no decision.
  await askForSpecification(window, REQUEST, async () => {
    const frame = `${THREAD} iframe.content-surface-frame`;
    // The running line sits under the agent's name: "Cooking… 0:05", folded, with a ticking clock.
    await window.waitUntil("SCN-301 the running line and its elapsed time", () => window.evaluateInFrame(frame, `(() => {
      const toggle = document.querySelector('.discussion-work.is-running .discussion-work-toggle');
      return toggle !== null && toggle.getAttribute('aria-expanded') === 'false' && /^Cooking… \\d+:\\d{2}$/.test(toggle.textContent);
    })()`));
    await window.screenshot("00-live-agent-work-collapsed");
    await window.evaluateInFrame(frame, `document.querySelector('.discussion-work-toggle').click()`);
    await window.waitUntil("SCN-301 live work steps", () => window.evaluateInFrame(frame, `(() => {
      const work = document.querySelector('.discussion-work.is-running');
      return work?.classList.contains('is-expanded') === true && work.querySelector('li:last-child')?.textContent.includes('fixture reported command');
    })()`));
    await window.screenshot("00-live-agent-work-expanded");
    writeFileSync(releaseFile, "release");
  });
  // SCN-301: the committed answer carries its duration in the name line; the steps opened while the
  // turn ran stay open for the same message.
  const frame = `${THREAD} iframe.content-surface-frame`;
  await window.waitUntil("the agent reply's work duration", () => window.evaluateInFrame(frame, `(() => {
    const toggle = document.querySelector('header > .discussion-work-toggle');
    return toggle !== null && /· \\d+(m \\d+)?s$/.test(toggle.textContent) && toggle.getAttribute('aria-expanded') === 'true';
  })()`));
  await window.screenshot("00-finished-agent-work-expanded");
  await window.evaluateInFrame(frame, `document.querySelector('header > .discussion-work-toggle').click()`);
  await window.screenshot("00-finished-agent-work");
  const reportedWork = await window.evaluateInFrame(frame, `(() => {
    document.querySelector('header > .discussion-work-toggle').click();
    return document.querySelector('.discussion-work-steps').textContent;
  })()`);
  if (!reportedWork.includes("fixture reported command") || reportedWork.includes("1 edit")) {
    throw new StepFailure(`SCN-301 reported work: ${JSON.stringify(reportedWork)}`);
  }
  await openReview(window);
  await window.clickByName("Reject", { role: "button" });
  // The card sits under the modal, so it is read from the DOM rather than waited for as visible.
  await window.waitUntil("the card to read Rejected", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${THREAD} ${CARD}`)})?.dataset.status === "Rejected"`));
  await window.waitUntil("the review to read as decided", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)})?.innerText ?? ""`)).includes("This proposal was rejected. Nothing was written."));
  if (await window.evaluate(`document.querySelector(${JSON.stringify(CREATE)}) !== null || document.querySelector(${JSON.stringify(FOLDER_INPUT)}) !== null`)) {
    throw new StepFailure("A rejected proposal still offers Create specification or a folder field.");
  }
  if (existsSync(destination)) throw new StepFailure("Rejecting a proposal wrote its folder.");
  await window.screenshot("00-rejected-review");
  await window.clickByName("Close", { role: "button" });
  await window.waitUntil("the review to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  const rejectedCard = await window.evaluate(`document.querySelector(${JSON.stringify(`${THREAD} ${CARD}`)}).innerText`);
  if (!rejectedCard.includes("Rejected") || !rejectedCard.includes("Show") || rejectedCard.includes("Review")) {
    throw new StepFailure(`The rejected card reads ${JSON.stringify(rejectedCard)}.`);
  }

  // The same discussion asks again: a new Pending card follows the rejected one. Nothing is written yet.
  await window.click(`${THREAD} textarea`);
  await window.type(FOLLOW_UP);
  await window.press("Enter");
  await waitForPendingCard(window);
  const card = await window.evaluate(`document.querySelector(${JSON.stringify(`${THREAD} ${CARD}[data-status="Pending"]`)}).innerText`);
  for (const part of ["Exports", "Revision 1", "3 files", "Waiting for review", "Review"]) {
    if (!card.includes(part)) throw new StepFailure(`The proposal card reads ${JSON.stringify(card)}; expected ${JSON.stringify(part)}.`);
  }
  if (existsSync(destination)) throw new StepFailure("The proposed folder exists before Create specification.");
  await window.screenshot("01-proposal-card");

  // The review: the files grouped like the document switcher, Read and Source, the plan.
  await openReview(window);
  const listed = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${DIALOG} .ps-list-heading, ${DIALOG} [role=option]`)})].map((item) => item.textContent)`);
  if (JSON.stringify(listed) !== JSON.stringify(["requirements.md", "design.md", "adrs/", "ADR-001-format.md"])) {
    throw new StepFailure(`The review lists ${JSON.stringify(listed)}.`);
  }
  if (!(await createEnabled(window))) throw new StepFailure("Create specification is not available for the proposed folder.");
  await window.screenshot("02-review-read");
  await window.clickByName("Source", { role: "radio" });
  await window.waitUntil("the exact source", () => window.evaluate(`(() => {
    const host = document.querySelector(${JSON.stringify(`${DIALOG} .source-view`)});
    return host?.shadowRoot?.textContent?.includes("## Requirements") ?? false;
  })()`));
  await window.clickByName("ADR-001-format.md", { role: "option" });
  await window.screenshot("03-review-source-subfolder");

  // An existing folder: the core's conflict names it and Create waits for another name.
  await typeFolder(window, EXISTING);
  const conflict = await previewText(window);
  if (!conflict.includes(`${root}/${EXISTING}`) || (await createEnabled(window))) {
    throw new StepFailure(`An existing folder previews as ${JSON.stringify(conflict)}; expected a conflict naming it with Create unavailable.`);
  }
  await window.screenshot("04-folder-conflict");
  await typeFolder(window, FOLDER);
  await window.waitUntil("Create specification to be available again", () => createEnabled(window));

  // The same review in the light appearance.
  await window.clickByName("Close", { role: "button" });
  await window.waitUntil("the review to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  await appearance(window, "Light");
  await window.screenshot("05-proposal-card-light");
  await openReview(window);
  await window.screenshot("06-review-light");
  await window.clickByName("Close", { role: "button" });
  await appearance(window, "Dark");
  await openReview(window);

  // Create specification: the files appear with their exact text, the window shows requirements.
  await window.waitUntil("Create specification to be available", () => createEnabled(window));
  await window.click(CREATE);
  await window.waitUntil("the review to close after creating", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 30_000 });
  for (const file of FILES) {
    const path = join(destination, ...file.relative_path.split("/"));
    if (!existsSync(path) || readFileSync(path, "utf8") !== file.source) {
      throw new StepFailure(`${file.relative_path} was not created with the reviewed text.`);
    }
  }
  await window.waitUntil("the new specification's requirements in the reader", () =>
    window.evaluateInFrame(`main.reader ${READER_FRAME}`, `document.querySelector("h1")?.textContent.includes("Exports") ?? false`),
    { timeout: 30_000 });
  const tab = await selectedFileTab(window);
  if (tab !== "Requirements") throw new StepFailure(`The file strip selects ${JSON.stringify(tab)}; expected Requirements.`);
  await window.screenshot("07-created-requirements");

  // The discussion moved into the specification: open in the Discussions panel with its card
  // Created, and first in the specification's list.
  await showDiscussionsPanel(window);
  await window.waitForSelector(`${PANEL_THREAD} ${CARD}[data-status="Created"]`, { timeout: 20_000 });
  await window.screenshot("08-moved-discussion");
  await showPanelList(window);
  await window.waitForSelector(`${PANEL_LIST} .discussion-row`);
  const first = await window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_LIST} .discussion-row-title`)})?.textContent ?? ""`);
  if (!REQUEST.startsWith(first.replace(/…$/, ""))) {
    throw new StepFailure(`The specification's first discussion is ${JSON.stringify(first)}; expected the moved one.`);
  }
}
