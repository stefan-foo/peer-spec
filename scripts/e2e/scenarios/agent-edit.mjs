// Steps that ask the scripted agent for an edit of the fixture specification and wait for its
// proposal, shared by the review scenarios (the fake provider changes files in the turn's workspace).
import { createHash, randomUUID } from "node:crypto";

import { invoke } from "./fake-provider.mjs";
import { PANEL, PANEL_THREAD, showPanelList } from "./fixture-project.mjs";

/** Same length-prefixed opaque retry digest as the desktop's Post submission. */
export function postDigest(body) {
  const hash = createHash("sha256");
  const append = (text) => {
    const bytes = Buffer.from(text);
    const length = Buffer.alloc(8);
    length.writeBigUInt64BE(BigInt(bytes.length));
    hash.update(length).update(bytes);
  };
  append(body);
  append("post");
  hash.update(Buffer.from([0]));
  append("");
  return hash.digest("hex");
}

/** The first catalog specification, which is the fixture's. */
export async function fixtureSpecification(window) {
  const catalog = await invoke(window, "catalog_view", {
    sort: {
      projects: "LastUpdate",
      specifications: "LastUpdate",
      manual_project_order: [],
    },
    query: "",
    visibility: "Complete",
  });
  const specification = catalog.projects.flatMap(
    (project) => project.specifications,
  )[0];
  if (specification === undefined)
    throw new Error("Fixture specification not discovered.");
  return specification;
}

/**
 * Posts `body` in a new discussion of the specification and starts a Request edit turn on it,
 * without waiting for the turn. Resolves with the discussion and the started run.
 */
export async function beginEditRequest(
  window,
  specificationId,
  body,
  title = "Edit request",
) {
  const draft = await invoke(window, "start_chat_draft", {
    owner: { Specification: { specification_id: specificationId } },
    draft_id: randomUUID(),
  });
  const saved = await invoke(window, "save_draft", {
    draft_id: draft.id,
    expected_revision: draft.revision,
    title,
    body,
  });
  const receipt = await invoke(window, "submit_and_act", {
    request: {
      draft_id: saved.id,
      draft_revision: saved.revision,
      submission_id: randomUUID(),
      content_digest: postDigest(body),
      to: { kind: "chat" }, answer_only: false,
      choice: null,
      refinement_id: null,
    },
  });
  const runId = randomUUID();
  await invoke(window, "begin_agent_action", {
    conversation_id: receipt.conversation_id,
    run_id: runId,
    expected_message_version: 1,
    trigger_message_id: receipt.message_id,
    intent: "RequestEdit",
    refinement_proposal_id: null,
  });
  return { conversationId: receipt.conversation_id, runId };
}

/**
 * Posts `body` in a new discussion of the specification and runs a Request edit turn on it. The
 * provider script has changed files in the turn's workspace by then; the core derives the proposal
 * from them. Resolves with the discussion and the completed run once the turn ended.
 */
export async function requestEdit(
  window,
  specificationId,
  body,
  title = "Edit request",
) {
  const { conversationId, runId } = await beginEditRequest(window, specificationId, body, title);
  await window.waitUntil(
    "the agent turn to complete",
    async () => {
      const run = await invoke(window, "agent_run", { run_id: runId });
      if (run.status === "Failed")
        throw new Error(run.error ?? "The turn failed without a diagnostic.");
      return run.status === "Completed";
    },
    { timeout: 30_000 },
  );
  return { conversationId, runId };
}

/**
 * Opens the thread of the edit request titled `title` in the Discussions panel, where its change card
 * is (SPEC-020 D8: the document shows nothing of a pending change).
 */
export async function openRequestThread(window, title) {
  await showPanelList(window);
  await window.waitUntil("the edit request's row", () => window.evaluate(`(() => {
    const row = [...document.querySelectorAll(${JSON.stringify(`${PANEL} [role=option]`)})].find((candidate) => candidate.textContent.includes(${JSON.stringify(title)}));
    if (row === undefined) return false;
    row.click();
    return true;
  })()`), { timeout: 30_000 });
  await window.waitForSelector(`${PANEL_THREAD} .change-card`, { timeout: 30_000 });
}

/** Starts reviewing in the document from the thread's change card: the file's row opens the review on it, then In document. */
export async function reviewInDocument(window, file) {
  await window.click(`${PANEL_THREAD} .change-card-file-row:has([data-path="${file}"])`);
  await window.waitForSelector('dialog[open] [role="listbox"][aria-label="Changed files"]');
  await window.clickByName("In document", { role: "button" });
  await window.waitForName("Review suggestions", { role: "toolbar" });
}

/** Chooses a file in the review page's file list. */
export async function selectReviewFile(window, path) {
  await window.click(`dialog[open] [role="option"]:has([data-path="${path}"])`);
}
