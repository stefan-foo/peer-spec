// Real UI and core, scripted JSONL provider: no model service or direct database fixture writes.
// SPEC-020 D8: a pending change shows nothing in the document until a review starts from the
// change card (a file's row, then In document); Done ends the review.
import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit, reviewInDocument } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
  setRecipient,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "review";
export const description =
  "a fake-provider change shows nothing in the document until a review starts from its change card; then overview marks and file-strip dots, traversal across files, exact displayed changes, review keys (J/K/A/R), undo of a held decision and Done";

const OVERVIEW = "main.reader .reader-overview";
const SCROLLER = "main.reader .content-surface-scroller";
const CHANGE_DOTS = ".document-bar .file-strip .file-strip-change-dot";
const EXCLUDED_FILE = "sitemap.xml";

export async function run(app) {
  await addFixtureProject(app);
  await openFixtureDocument(app.window, "requirements.md", "E2E-001 Reading fixture");
  await postBlockComment(app.window);
  // Pinned beside the document (a new data directory floats it), so the document bar stays reachable.
  await pinDiscussionsPanel(app.window);
  const specification = await fixtureSpecification(app.window);
  const paths = ["requirements.md", "design.md"];
  const edits = await Promise.all(paths.map(async (relative_path) => {
    const snapshot = await invoke(app.window, "read_document", { specification_id: specification.id, relative_path });
    return { relative_path, expected_revision: snapshot.revision, after_source: snapshot.source + "\n## Review fixture\n\nAccepted in place.\n" };
  }));
  // The core derives a proposal for the two documents and records the excluded file separately.
  await installFakeProvider(app, "Exercise in-place review with disposable source files.\n\nFixture suggestions ready for review.", {
    workspaceSteps: [
      ...edits.map((edit) => ({ write: { path: edit.relative_path, contents: edit.after_source } })),
      { write: { path: EXCLUDED_FILE, contents: "<urlset/>" } },
    ],
  });
  const { runId } = await requestEdit(app.window, specification.id, "Suggest the fixture changes for in-place review.", "Review fixture");
  const run = await invoke(app.window, "agent_run", { run_id: runId });
  if (!run.excluded_files?.some((file) => file.relative_path === EXCLUDED_FILE && file.reason === "NotText")) {
    throw new StepFailure(`The fixture did not exclude ${EXCLUDED_FILE} from the suggestion.`);
  }
  // The change is a card in the discussion's thread; the document shows nothing of it (D8).
  await openRequestThread(app.window, "Review fixture");
  await expectCard(app.window);
  const thread = await app.window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}).textContent`);
  if (thread.includes("Not included in the suggestion") || thread.includes(EXCLUDED_FILE)) {
    throw new StepFailure("The discussion shows a file left out of the suggestion.");
  }
  await expectDocumentShowsNoChanges(app.window);
  await app.window.screenshot("00-change-card");
  await reviewInDocument(app.window, "requirements.md");
  // The floating pill (prototype `.revbar`) shows what is left; the per-file counts are its tooltip.
  await app.window.waitUntil("the review pill to count both files' changes", () => app.window.evaluate(`(() => {
    const counts = document.querySelector('.reader-review-bar .reader-review-counts');
    return counts !== null && counts.innerText.includes('2 left') &&
      counts.title.includes('1 change in requirements.md') && counts.title.includes('1 change in design.md');
  })()`));
  await app.window.waitUntil("core diff slots in requirements", () => app.window.evaluateInFrame(READER_FRAME,
    "document.querySelector('.peer-spec-inline-slot .peer-spec-proposal-diff') !== null"));
  await app.window.screenshot("01-in-place");
  // Done ends the review: the document shows nothing again, and the review can start again.
  await app.window.clickByName("Done", { role: "button" });
  await expectDocumentShowsNoChanges(app.window);
  await reviewInDocument(app.window, "requirements.md");
  await app.window.waitUntil("core diff slots in requirements again", () => app.window.evaluateInFrame(READER_FRAME,
    "document.querySelector('.peer-spec-inline-slot .peer-spec-proposal-diff') !== null"));
  await checkOverview(app.window);
  // Inventory order puts design.md before requirements.md, so Previous opens design and Next returns.
  await app.window.clickByName("Previous suggested change", { role: "button" });
  await app.window.waitUntil("Previous to open design", () => app.window.evaluateInFrame(READER_FRAME, "document.querySelector('h1')?.textContent.includes('E2E-001 Design') ?? false"));
  await app.window.clickByName("Next suggested change", { role: "button" });
  await app.window.waitUntil("Next to return to requirements", () => app.window.evaluateInFrame(READER_FRAME, "document.querySelector('h1')?.textContent.includes('E2E-001 Reading fixture') ?? false"));
  // Review keys act on the focused change: K and J step like [ and ], and the bar shows the position.
  await app.window.waitForSelector(".reader-review-position");
  await expectPosition(app.window, "Change 2 of 2");
  await app.window.press("k");
  await app.window.waitUntil("K to open design", () => app.window.evaluateInFrame(READER_FRAME, "document.querySelector('h1')?.textContent.includes('E2E-001 Design') ?? false"));
  await expectPosition(app.window, "Change 1 of 2");
  await app.window.press("j");
  await app.window.waitUntil("J to return to requirements", () => app.window.evaluateInFrame(READER_FRAME, "document.querySelector('h1')?.textContent.includes('E2E-001 Reading fixture') ?? false"));
  await expectPosition(app.window, "Change 2 of 2");
  // R is held for the undo window, so Ctrl+Z cancels it and nothing reaches the core.
  await app.window.press("r");
  await app.window.waitForText("Rejecting suggestion in requirements.md");
  await app.window.press("z", { ctrl: true });
  await app.window.waitForText("Decision undone");
  await expectUnchanged(app.window, specification.id, edits);
  // A holds the accept for the undo window: the source is untouched until the core confirms it.
  await app.window.press("a");
  await app.window.waitForText("Accepting change in requirements.md");
  await expectUnchanged(app.window, specification.id, edits);
  await app.window.waitUntil("block acceptance to update exact saved source", async () => (await invoke(app.window, "read_document", {
    specification_id: specification.id, relative_path: "requirements.md",
  })).source === edits[0].after_source);
  await app.window.waitForName("Accept all 1 change in 1 file in this specification", { role: "button" });
  // The bar disables Accept all while the specification's suggestions are read again, once per
  // change notice of the accepted block; click only after it stayed enabled for a moment.
  await app.window.waitUntil("Accept all to stay enabled", () => app.window.evaluate(`new Promise((resolve) => {
    const enabled = () => document.querySelector('[aria-label="Accept all 1 change in 1 file in this specification"]')?.disabled === false;
    if (!enabled()) resolve(false);
    else setTimeout(() => resolve(enabled()), 1000);
  })`));
  await app.window.screenshot("02-block-accepted");
  await app.window.clickByName("Accept all 1 change in 1 file in this specification", { role: "button" });
  await app.window.waitUntil("all suggestions decided", () => app.window.evaluate("document.querySelector('.reader-review-bar') === null"));
  await app.window.waitUntil("the file strip to drop its change dots", () =>
    app.window.evaluate(`document.querySelector(${JSON.stringify(CHANGE_DOTS)}) === null`));
  for (const edit of edits) {
    const snapshot = await invoke(app.window, "read_document", { specification_id: specification.id, relative_path: edit.relative_path });
    if (snapshot.source !== edit.after_source) throw new Error(`${edit.relative_path} does not match the accepted fixture evidence.`);
  }
  await app.window.screenshot("03-all-accepted");
  const notices = await app.window.evaluate(`[...document.querySelectorAll(".content-surface-diagnostics")].map((notice) => notice.innerText).join(" | ")`);
  if (notices !== "") throw new StepFailure(`The reader shows diagnostics: ${notices}`);
}

/** The card names both changed files with counts (file rows, SPEC-020 D8). */
async function expectCard(window) {
  const card = await window.evaluate(`(() => {
    const card = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .change-card`)});
    return { title: card.querySelector(".change-card-title")?.textContent ?? "",
      files: [...card.querySelectorAll(".change-card-file-row .changed-file-name")].map((name) => name.dataset.path) };
  })()`);
  if (card.title !== "2 files changed" || card.files.toSorted().join() !== "design.md,requirements.md") {
    throw new StepFailure(`The change card reads ${JSON.stringify(card)}; expected "2 files changed" listing both documents.`);
  }
}

/** Nothing of a pending change is in the document or its toolbar outside a review (D8). */
async function expectDocumentShowsNoChanges(window) {
  const shown = await window.evaluate(`({
    toolbar: document.querySelector('[role=toolbar][aria-label="Review suggestions"]') !== null,
    diamonds: document.querySelectorAll(${JSON.stringify(`${OVERVIEW} .reader-overview-suggestion`)}).length,
  })`);
  const slots = await window.evaluateInFrame(READER_FRAME, "document.querySelectorAll('.peer-spec-inline-slot').length");
  if (shown.toolbar || shown.diamonds !== 0 || slots !== 0) {
    throw new StepFailure(`The document shows pending changes outside a review: ${JSON.stringify({ ...shown, slots })}.`);
  }
}

async function expectPosition(window, text) {
  const shown = await window.evaluate("document.querySelector('.reader-review-position')?.textContent ?? ''");
  if (shown !== text) throw new StepFailure(`Review position is "${shown}", expected "${text}".`);
}

/** Neither edited file changed yet: a held decision has not been sent. */
async function expectUnchanged(window, specificationId, edits) {
  for (const edit of edits) {
    const snapshot = await invoke(window, "read_document", { specification_id: specificationId, relative_path: edit.relative_path });
    if (snapshot.source === edit.after_source) throw new StepFailure(`${edit.relative_path} changed before a decision was sent.`);
  }
}

/** Posts a comment on a word of the first paragraph (comment pointer mode), so the overview has a discussion mark. */
async function postBlockComment(window) {
  await pointAtWord(window, "c", "small");
  await setRecipient(window, POINTED_COMPOSER, "chat");
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type("E2E overview comment");
  await window.press("Enter");
  // The composer closes once posted and the Discussions panel shows the new thread.
  await window.waitForSelector(PANEL_THREAD);
  await showPanelList(window);
}

/**
 * The overview track beside the reader's scroll bar: a discussion bar and a suggestion diamond with
 * an accessible summary, the title bar's change dots on both changed files, a wheel over the track
 * scrolling the reader, and the discussion mark opening its thread in the Discussions panel.
 */
async function checkOverview(window) {
  await window.waitForSelector(`${OVERVIEW} .reader-overview-discussion`);
  await window.waitForSelector(`${OVERVIEW} .reader-overview-suggestion`);
  const summary = await window.evaluate(`document.querySelector(${JSON.stringify(OVERVIEW)}).getAttribute("aria-label")`);
  if (!/1 block discussions, 1 suggested changes/.test(summary ?? "")) throw new StepFailure(`Overview summary: ${String(summary)}`);
  const dots = await window.evaluate(`document.querySelectorAll(${JSON.stringify(CHANGE_DOTS)}).length`);
  if (dots !== 2) throw new StepFailure(`Expected change dots on requirements and design, found ${String(dots)}.`);
  await window.screenshot("01b-overview-marks");
  const scrollable = await window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(SCROLLER)});
    scroller.scrollTop = 0;
    return scroller.scrollHeight > scroller.clientHeight;
  })()`);
  if (!scrollable) throw new StepFailure("The reader does not overflow, so the wheel check cannot run.");
  const track = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(OVERVIEW)}).getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height - 20 };
  })()`);
  await window.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: track.x, y: track.y, deltaX: 0, deltaY: 120 });
  await window.waitUntil("a wheel over the overview to scroll the reader", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop`)) > 0);
  await window.click(`${OVERVIEW} .reader-overview-discussion`);
  await window.waitForSelector(`${PANEL_THREAD} .discussion-passage-quote`);
  await window.screenshot("01c-overview-discussion-opened");
  await showPanelList(window);
}
