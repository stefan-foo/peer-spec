// Real UI and core, scripted JSONL provider: no model service or direct database fixture writes.
import { randomUUID, createHash } from "node:crypto";
import { copyFileSync, existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument, READER_FRAME } from "./fixture-project.mjs";

export const name = "review";
export const description =
  "place fake-provider suggestions, show overview marks and file-strip dots, traverse files and accept exact displayed changes";

const OVERVIEW = ".content-view:has(main.reader) .reader-overview";
const SCROLLER = ".content-view:has(main.reader) .content-surface-scroller";
const CHANGE_DOTS = ".titlebar-content .file-strip .file-strip-change-dot";

const invoke = (window, command, args = {}) => window.evaluate(
  `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`,
);

/** Mirrors the core tests' scripted provider, including a simulated probe (not containment proof). */
function providerScript(edits) {
  const boundary = {
    model: "${/params/model}", reasoningEffort: "high", modelProvider: "fixture",
    approvalPolicy: "never", approvalsReviewer: "user", activePermissionProfile: { id: "peer-ask", extends: null },
    cwd: "${/params/cwd}", runtimeWorkspaceRoots: "${/params/runtimeWorkspaceRoots}", instructionSources: [],
    thread: { id: "review-thread", ephemeral: false, cwd: "${/params/cwd}", environments: [{
      environmentId: "local", cwd: "${/params/cwd}", runtimeWorkspaceRoots: "${/params/runtimeWorkspaceRoots}",
    }] },
  };
  // The current plan adds denied reads after three successful preconditions. Match its exact
  // argument count with ascending absent-index rules; do not touch any denied-read fixture.
  const probeRules = Array.from({ length: 26 }, (_, index) => {
    const checks = index + 7;
    const stdout = "peer-spec-probe 2\n" + Array.from({ length: checks }, (_, i) => `${i}\t${i < 3 ? "succeeded" : "refused"}\n`).join("");
    return { method: "command/exec", when: [{ pointer: `/params/command/${1 + checks * 2}`, absent: true }], steps: [
      { write: { path: "${/params/command/2}", contents: "peer-spec-probe" } },
      { respond: { exitCode: 0, stdout } },
    ] };
  });
  const text = JSON.stringify({ answer: "Fixture suggestions ready for review.", proposal: {
    rationale: "Exercise in-place review with disposable source files.", predecessor_id: null, edits,
  } });
  return {
    schema: { exit: 0, files: { "TurnStartParams.json": {
      properties: { additionalContext: { additionalProperties: { $ref: "#/definitions/AdditionalContextEntry" } } },
      definitions: {
        AdditionalContextEntry: { properties: { value: { type: "string" }, kind: { $ref: "#/definitions/AdditionalContextKind" } } },
        AdditionalContextKind: { enum: ["untrusted", "application"] },
      },
    } } },
    rules: [
      { method: "model/list", steps: [{ respond: { data: [{ model: "fixture", displayName: "Fixture", description: "",
        supportedReasoningEfforts: [{ reasoningEffort: "high" }], defaultReasoningEffort: "high", hidden: false }], nextCursor: null } }] },
      { method: "config/read", steps: [{ respond: { config: { windows: { sandbox: "elevated" }, web_search: "disabled", features: {} } } }] },
      ...probeRules,
      { method: "thread/start", steps: [{ respond: boundary }] },
      { method: "turn/start", steps: [
        { respond: { turn: { id: "review-turn" } } },
        { emit: { method: "item/completed", params: { threadId: "${/params/threadId}", turnId: "review-turn",
          item: { id: "review-answer", type: "agentMessage", phase: "final_answer", text } } } },
        { emit: { method: "turn/completed", params: { threadId: "${/params/threadId}", turn: { id: "review-turn", status: "completed" } } } },
      ] },
    ],
  };
}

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
  const fake = process.env.PEER_SPEC_E2E_FAKE_CODEX ?? join(process.env.LOCALAPPDATA, "peerspec-target", "debug", "fake-codex.exe");
  if (!existsSync(fake)) throw new Error("Build the repository's fake-codex binary first or set PEER_SPEC_E2E_FAKE_CODEX; this scenario never uses a real provider.");
  const executable = join(app.runDirectory, "provider.exe");
  const scriptPath = join(app.runDirectory, "provider.json");
  copyFileSync(fake, executable);
  await addFixtureProject(app);
  await openFixtureDocument(app.window, "requirements.md", "E2E-001 Reading fixture");
  await postBlockComment(app.window);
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
  writeFileSync(scriptPath, JSON.stringify(providerScript(edits)));
  await invoke(app.window, "configure_agent", { configuration: { executable_path: executable,
    model: { provider: "Codex", model_id: "fixture" }, reasoning_effort: "high", mcp_servers_enabled: false,
    plugins_enabled: false, skills_enabled: false, debug_diagnostics: false } });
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
  await app.window.waitForText("1 change in requirements.md");
  await app.window.waitForText("1 change in design.md");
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
  await app.window.click(".reader-suggestion-actions button:first-child");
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

/** Posts a comment on the first block from the renderer's start control, so the overview has a discussion mark. */
async function postBlockComment(window) {
  await window.waitUntil("the reader's control to start a block discussion", () => window.evaluateInFrame(READER_FRAME,
    `(() => { const control = document.querySelector("button.discussion-start-control"); control?.click(); return control !== null; })()`));
  await window.waitForSelector(".inline-card .composer textarea");
  const set = await window.evaluate(`(() => {
    const select = document.querySelector('.inline-card select[aria-label="Message mode"]');
    if (select === null) return false;
    select.value = "comment";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);
  if (!set) throw new StepFailure("No Message mode pop-up in the inline card.");
  await window.click(".inline-card .composer textarea");
  await window.type("E2E overview comment");
  await window.press("Enter");
  await window.waitForName("Open in Discussions", { role: "button" });
  await window.press("Escape");
}

/**
 * The overview track beside the reader's scroll bar: a discussion bar and a suggestion diamond with
 * an accessible summary, the title bar's change dots on both changed files, a wheel over the track
 * scrolling the reader, and the discussion mark opening its card.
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
  await window.waitForName("Open in Discussions", { role: "button" });
  await window.screenshot("01c-overview-discussion-opened");
  await window.press("Escape");
}
