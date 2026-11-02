// The built-in /design chat command remains visible and delivers the design and canvas guide.
// The generated screen is reviewed and accepted through the ordinary proposal flow.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { sendMessage, startDiscussion, waitForCards } from "./conversation-steps.mjs";
import { DESIGN_BAR, DESIGN_BUTTON, DESIGN_FRAME, inDesign } from "./design-steps.mjs";
import { chooseDocument, closeDocumentsPopover, listedDocuments, openDocumentsPopover, searchDocuments } from "./documents-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  recipient,
  selectedFileTab,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "design-create";
export const description =
  "/design in chat delivers the built-in guide, stays in the transcript and produces a reviewable screen; the specification menu has no redundant design action";

const SETTINGS = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-create", "settings.html"), "utf8");
const DESIGN = "designs/settings.html";
const BACKEND_ONLY = "E2E-002-backend-only";
const MENU = '[role="menu"]';

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

/** The fixture specification (the catalog's first by update time may be the backend-only one). */
async function fixtureSpecification(window) {
  const catalog = await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
    query: "",
    visibility: "Complete",
  });
  const found = catalog.projects.flatMap((project) => project.specifications).find((specification) => specification.relative_path.endsWith(FIXTURE_SPECIFICATION));
  if (found === undefined) throw new StepFailure("The fixture specification is not in the catalog.");
  return found;
}

const theme = (window) => window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);

/** A screenshot named for the current appearance. */
async function shot(window, label) {
  await window.screenshot(`${label}-${await theme(window)}`);
}

/** Chooses the appearance in Settings > General and returns to the workspace. */
async function setTheme(window, appearance) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  await window.waitUntil(`the window theme to be ${appearance}`, async () => (await theme(window)) === appearance.toLowerCase());
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** The labels of the open menu's entries, in order, with its section headers. */
const menuLabels = (window) =>
  window.evaluate(`[...document.querySelectorAll('${MENU} .ps-menu-label, ${MENU} .ps-menu-header')].map((item) => item.textContent.trim())`);

/** Opens the Documents pop-up of the shown specification and returns the rows of its tree. */
async function openDocumentsPopup(window) {
  await openDocumentsPopover(window);
  return listedDocuments(window);
}

/** Whether the pop-up's tree lists the `designs` folder (the folder is closed unless it holds the shown file). */
const hasDesignsFolder = (rows) => rows.some((row) => row.kind === "folder" && row.path === "designs");

/** Opens the ⋯ menu of the specification row whose title starts with `title` and returns its labels. */
async function openSpecificationMenu(window, title) {
  await window.click(`[role=treeitem] button[aria-label^="Actions for ${title}"]`);
  await window.waitForSelector(MENU);
  return menuLabels(window);
}

/** Whether a design control is on screen (the Design mode button, the design bar). */
const designControls = (window) =>
  window.evaluate(`({
    button: document.querySelector(${JSON.stringify(DESIGN_BUTTON)}) !== null,
    bar: document.querySelector(${JSON.stringify(DESIGN_BAR)}) !== null,
  })`);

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
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  const backendOnly = join(app.projectDirectory, ".specs", BACKEND_ONLY);
  mkdirSync(backendOnly, { recursive: true });
  writeFileSync(join(backendOnly, "requirements.md"), "# Backend only\n\nA specification of Markdown documents; no design anywhere.\n");
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Added the settings screen.\n\nWrote designs/settings.html.", {
    requests,
    workspaceSteps: [{ write: { path: DESIGN, contents: SETTINGS } }],
  });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // D67: no design control and no designs folder where there is no design.
  let documents = await openDocumentsPopup(window);
  check(!hasDesignsFolder(documents), `A specification without designs lists a designs folder: ${JSON.stringify(documents.map((row) => row.path))}.`);
  await closeDocumentsPopover(window);
  const none = await designControls(window);
  check(!none.button && !none.bar, `A specification without designs shows design controls: ${JSON.stringify(none)}.`);

  const items = await openSpecificationMenu(window, "E2E-001");
  check(!items.includes("Design a screen…"), "The obsolete specification-menu entry is still present.");
  await window.press("Escape");
  await startDiscussion(window);
  const field = `${PANEL_THREAD} .composer textarea`;
  await window.type("/des");
  await window.waitUntil("the built-in design command", () =>
    window.evaluate(`document.querySelector('.skill-popup-name')?.textContent === '/design'`));
  await shot(window, "01-command");
  await window.press("Enter");
  await window.waitUntil("the selected command to stay in the field", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(field)})?.value === '/design '`));
  await window.waitUntil("the composer to send to your agent", async () => (await recipient(window, PANEL_THREAD)) === "own_agent");
  await shot(window, "02-composer");
  await sendMessage(window, "A settings screen with a profile form");
  await window.waitUntil("the command in the transcript", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)})?.textContent.includes('/design A settings screen')`));

  // The turn carries the design guide for a new screen and no design request (REQ-187.2); the new file
  // arrives as an added file of an ordinary proposal (REQ-187.1, SCN-484).
  const contexts = await window.waitUntil("the agent's turn", () => {
    const found = turnContexts(requests);
    return found.length >= 1 ? found : null;
  }, { timeout: 60_000 });
  const guide = contexts[0].peerspec_design_guide;
  check(guide?.kind === "application", `The turn holds no design guide: ${JSON.stringify(Object.keys(contexts[0]))}.`);
  check(guide.value.includes("self-contained .html file") && guide.value.includes("JSON Canvas 1.0"), "The guide does not describe a new screen.");
  check(contexts[0].peerspec_design_request === undefined, "The turn holds a design request although it names no place.");
  const [card] = await waitForCards(window, 1, (cards) => cards[0].buttons.includes("Accept"), "the change card with Accept");
  // The card's controls are laid out again (briefly absent) whenever the transcript renders anew,
  // so its text is read once it is there again.
  const text = await window.waitUntil("the change card's text", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .proposal-card`)})?.innerText ?? null`));
  check(text.includes("settings.html"), `The change card does not list the added file: ${JSON.stringify(card)} ${JSON.stringify(text)}.`);
  check(!existsSync(join(folder, DESIGN)), "The design exists before Accept.");
  // SCN-484, REQ-186: the new design previews in the review, after side only, with its elements outlined.
  await window.click(`${PANEL_THREAD} .change-card-file-row`);
  await window.waitForName("Suggested changes", { role: "dialog" });
  const renderedCard = await window.waitUntil("the new design previewed in the review", () =>
    window.evaluate(`(() => {
      const root = document.querySelector("dialog[open] .rendered-review");
      if (root === null) return null;
      const frames = [...root.querySelectorAll("iframe.rendered-review-frame")].map((frame) => frame.dataset.side);
      const outlines = root.querySelectorAll('.design-mark[data-kind="added"]').length;
      return frames.length > 0 && outlines > 0 ? { frames, outlines, labels: root.querySelectorAll(".rendered-review-label").length } : null;
    })()`), { timeout: 30_000 });
  check(renderedCard.frames.join() === "after" && renderedCard.labels === 0, `The new design's preview renders ${JSON.stringify(renderedCard)}; expected only the after side, unlabelled.`);
  await window.waitUntil("the new design's title in the preview", () =>
    window.evaluateInFrame("dialog[open] iframe.rendered-review-frame", `document.getElementById("title")?.textContent === "Settings"`), { timeout: 20_000 });
  await shot(window, "03-review-preview");
  await window.press("Escape");
  await window.waitUntil("the review to close", () => window.evaluate(`document.querySelector("dialog[open]") === null`));
  await window.waitUntil("Accept on the change card", () =>
    window.evaluate(`(() => { const accept = [...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} .proposal-card button`)})].find((button) => button.textContent.trim() === "Accept"); accept?.click(); return accept !== undefined; })()`));
  await window.waitUntil("the design on disk", () => existsSync(join(folder, DESIGN)), { timeout: 30_000 });
  check(readFileSync(join(folder, DESIGN), "utf8") === SETTINGS, "The accepted design differs from the agent's file.");

  // REQ-187.3: the Documents pop-up now lists the designs folder, finds the design by its path, and it opens rendered.
  await window.waitUntil("the designs folder", async () => {
    if (hasDesignsFolder(await openDocumentsPopup(window))) return true;
    await closeDocumentsPopover(window);
    return false;
  }, { timeout: 20_000 });
  await shot(window, "04-designs-folder");
  const found = await searchDocuments(window, DESIGN);
  check(found.some((match) => match.path === DESIGN), `The Documents pop-up does not find the design by its path: ${JSON.stringify(found)}.`);
  await chooseDocument(window, DESIGN);
  await window.waitForSelector(DESIGN_FRAME, { timeout: 20_000 });
  await window.waitUntil("the design to render", () => inDesign(window, `document.getElementById("title")?.textContent === "Settings"`), { timeout: 20_000 });
  check((await selectedFileTab(window))?.includes(DESIGN), `The file strip names ${JSON.stringify(await selectedFileTab(window))}; expected ${DESIGN}.`);
  await shot(window, "05-design-open");

  // D67: a specification without designs keeps only the menu item.
  await window.clickByName(BACKEND_ONLY, { role: "treeitem" });
  await window.waitUntil("the backend-only specification to be shown", () => window.evaluateInFrame("iframe.content-surface-frame", `document.querySelector("h1")?.textContent.includes("Backend only") ?? false`), { timeout: 20_000 });
  const plain = await designControls(window);
  check(!plain.button && !plain.bar, `A backend-only specification shows design controls: ${JSON.stringify(plain)}.`);
  documents = await openDocumentsPopup(window);
  check(!hasDesignsFolder(documents), `A backend-only specification lists a designs folder: ${JSON.stringify(documents.map((row) => row.path))}.`);
  await closeDocumentsPopover(window);
  const only = await openSpecificationMenu(window, "E2E-002");
  check(!only.includes("Design a screen…"), "The backend-only menu still has the obsolete design action.");
  await shot(window, "06-backend-only-menu");
  await window.press("Escape");

  // The other appearance: the menu, the designs folder and the design.
  const first = await theme(window);
  await setTheme(window, first === "dark" ? "Light" : "Dark");
  await openSpecificationMenu(window, "E2E-002");
  await shot(window, "06-backend-only-menu");
  await window.press("Escape");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitForSelector(DESIGN_FRAME, { timeout: 20_000 });
  await openDocumentsPopup(window);
  await shot(window, "04-designs-folder");
  await closeDocumentsPopover(window);
  await shot(window, "05-design-open");
  const discussions = await invoke(window, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  const proposals = await invoke(window, "list_proposals", { conversation_id: discussions.items[0].id, after_ordinal: 0 });
  check(proposals.length === 1 && proposals[0].status === "Accepted", `The discussion's proposals read ${JSON.stringify(proposals.map((proposal) => proposal.status))}; expected one Accepted.`);
}
