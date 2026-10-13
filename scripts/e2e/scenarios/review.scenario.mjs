// Real UI and core, scripted JSONL provider: no model service or direct database fixture writes.
import { randomUUID, createHash } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
  setMessageMode,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "review";
export const description =
  "place fake-provider suggestions, show overview marks and file-strip dots, traverse files and accept exact displayed changes, review keys (J/K/A/R) and undo of a held decision";

const OVERVIEW = "main.reader .reader-overview";
const SCROLLER = "main.reader .content-surface-scroller";
const CHANGE_DOTS = ".document-bar .file-strip .file-strip-change-dot";

/** Same length-prefixed opaque retry digest as the desktop's Post submission. */
function postDigest(body) {
  const hash = createHash("sha256");
  const append = (text) => {
    const bytes = Buffer.from(text);
    const length = Buffer.alloc(8);
    length.writeBigUInt64BE(BigInt(bytes.length));
    hash.update(length).update(bytes);
  };
  append(body); append("post"); hash.update(Buffer.from([0])); append("");
  return hash.digest("hex");
}

export async function run(app) {
  await addFixtureProject(app);
  await openFixtureDocument(app.window, "requirements.md", "E2E-001 Reading fixture");
  await postBlockComment(app.window);
  // Pinned beside the document (a new data directory floats it), so the document bar stays reachable.
  await pinDiscussionsPanel(app.window);
  const catalog = await invoke(app.window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete",
  });
  const specification = catalog.projects.flatMap((project) => project.specifications)[0];
  if (specification === undefined) throw new Error("Fixture specification not discovered.");
  const paths = ["requirements.md", "design.md"];
  const edits = await Promise.all(paths.map(async (relative_path) => {
    const snapshot = await invoke(app.window, "read_document", { specification_id: specification.id, relative_path });
    return { relative_path, expected_revision: snapshot.revision, after_source: snapshot.source + "\n## Review fixture\n\nAccepted in place.\n" };
  }));
  await installFakeProvider(app, JSON.stringify({ answer: "Fixture suggestions ready for review.", proposal: {
    rationale: "Exercise in-place review with disposable source files.", predecessor_id: null, edits,
  } }));
  const draft = await invoke(app.window, "start_chat_draft", { owner: { Specification: { specification_id: specification.id } }, draft_id: randomUUID() });
  const body = "Suggest the fixture changes for in-place review.";
  const saved = await invoke(app.window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: "Review fixture", body });
  const receipt = await invoke(app.window, "submit_and_act", { request: { draft_id: saved.id, draft_revision: saved.revision,
    submission_id: randomUUID(), content_digest: postDigest(body), mode: "Post", target_run: null, choice: null, refinement_id: null } });
  const runId = randomUUID();
  await invoke(app.window, "begin_agent_action", { conversation_id: receipt.conversation_id, run_id: runId,
    expected_message_version: 1, trigger_message_id: receipt.message_id, intent: "RequestEdit", refinement_proposal_id: null });
  await app.window.waitUntil("the fixture proposal to complete", async () => {
    const run = await invoke(app.window, "agent_run", { run_id: runId });
    if (run.status === "Failed") throw new Error(run.error ?? "Fixture turn failed without a diagnostic.");
    return run.status === "Completed";
  }, { timeout: 30_000 });
  await app.window.waitForName("Review suggestions", { role: "toolbar" });
  // The floating pill (prototype `.revbar`) shows what is left; the per-file counts are its tooltip.
  await app.window.waitUntil("the review pill to count both files' changes", () => app.window.evaluate(`(() => {
    const counts = document.querySelector('.reader-review-bar .reader-review-counts');
    return counts !== null && counts.innerText.includes('2 left') &&
      counts.title.includes('1 change in requirements.md') && counts.title.includes('1 change in design.md');
  })()`));
  await app.window.clickByName("Next suggested change", { role: "button" });
  await app.window.waitUntil("core diff slots in requirements", () => app.window.evaluateInFrame(READER_FRAME,
    "document.querySelector('.peer-spec-inline-slot .peer-spec-proposal-diff') !== null"));
  await app.window.screenshot("01-in-place");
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
  await setMessageMode(window, POINTED_COMPOSER, "comment");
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
