// Steps for scenarios that talk to the scripted agent through the Discussions panel's composer
// (SPEC-020): start a discussion, send what the field holds, read the transcript and the change cards.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { PANEL, PANEL_THREAD, pinDiscussionsPanel, recipient, sendButton, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";

/** The open thread's transcript frame, and its composer field. */
export const TRANSCRIPT = `${PANEL_THREAD} iframe.content-surface-frame`;
export const FIELD = `${PANEL_THREAD} .composer textarea`;

/** The status of an agent run as the core reports it ("Running", "Stopped", "Completed"…). */
export const runStatus = async (window, runId) => (await invoke(window, "agent_run", { run_id: runId })).status;

/** The fixture project's only specification, as the catalog lists it. */
export async function fixtureSpecification(window) {
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  return specification;
}

/** Shows the Discussions panel pinned and opens the thread of the discussion whose row holds `text`. */
export async function openDiscussionRow(window, text) {
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const rows = `document.querySelectorAll('${PANEL} [role=option]')`;
  const row = `[...${rows}].find((row) => row.textContent.includes(${JSON.stringify(text)}))`;
  await window.waitUntil(`the discussion row ${JSON.stringify(text)}`, async () => window.evaluate(`!!${row}`), { timeout: 60_000 });
  await window.evaluate(`${row}.click()`);
}

/** Starts a specification-wide discussion from the panel's start field and waits until its composer has the focus. */
export async function startDiscussion(window) {
  await showPanelList(window);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${FIELD}:focus`);
}

/**
 * Types `text` into the open thread's composer and sends it with Enter, once the core's answer to
 * "can this be sent" (Send enabled) has arrived: an Enter before it is ignored.
 */
export async function sendMessage(window, text) {
  await window.click(FIELD);
  await window.type(text);
  await window.waitUntil("Send to be enabled", async () => (await sendButton(window, PANEL_THREAD))?.disabled === false);
  await window.press("Enter");
}

/** Keeps `text` as a follow-up of the discussion's running turn (`mode` Ask answers only) and returns its id. */
export async function queueFollowUp(window, conversationId, text, mode) {
  let draft = await invoke(window, "start_reply_draft", {
    conversation_id: conversationId,
    draft_id: randomUUID(),
  });
  draft = await invoke(window, "save_draft", {
    draft_id: draft.id,
    expected_revision: draft.revision,
    title: draft.title,
    body: text,
  });
  const id = randomUUID();
  const receipt = await invoke(window, "queue_follow_up", {
    request: {
      draft_id: draft.id,
      draft_revision: draft.revision,
      submission_id: id,
      content_digest: id,
      answer_only: mode === "Ask",
      choice: null,
      steer: false,
    },
  });
  if (!("Queued" in receipt))
    throw new StepFailure(
      `"${text}" was not kept as a follow-up: ${JSON.stringify(receipt)}`,
    );
  return receipt.Queued.follow_up_id;
}

/** Waits until the thread's transcript holds `text`. */
export const transcriptShows = (window, text) =>
  window.waitUntil(
    `the thread to show ${JSON.stringify(text)}`,
    () => window.evaluateInFrame(TRANSCRIPT, `document.body.innerText.includes(${JSON.stringify(text)})`),
    { timeout: 60_000 },
  );

/**
 * How many messages the specification's only discussion holds from the person and from agents, read
 * from the core, so a turn the scenario did not expect (or one it expects not to run) shows up.
 */
export async function messageCounts(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", {
    specification_id: specificationId,
    scope: null,
    filter: "All",
    sort: "OldestCreated",
    cursor: null,
  });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const { messages } = await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 });
  const human = messages.filter((message) => message.author === "LocalHuman").length;
  return { human, agent: messages.length - human };
}

/** Fails unless the open thread's composer sends to `expected` (`chat` or `own_agent`). */
export async function expectRecipient(window, expected) {
  const to = await recipient(window, PANEL_THREAD);
  if (to !== expected) throw new StepFailure(`The thread's To chip reads ${JSON.stringify(to)}; expected ${expected}.`);
}

/** Fails when the thread's composer still draws the controls that To replaced (agent tag, Ask / Edit). */
export async function expectNoOldControls(window) {
  const found = await window.evaluate(`(() => {
    const thread = document.querySelector(${JSON.stringify(PANEL_THREAD)});
    return thread.querySelector('[role="radiogroup"][aria-label="Agent action"], .composer-tag, .composer-tag-name') !== null
      || [...thread.querySelectorAll("button")].some((button) => button.textContent.trim() === "@ Agent");
  })()`);
  if (found) throw new StepFailure("The thread's composer still draws an agent tag or an Ask / Edit control.");
}

/** Turns "Auto-accept edits" on for the specification, as its panel menu's switch does. */
export async function enableAutoAccept(window, specificationId) {
  const activity = await invoke(window, "editing_activity", { specification_id: specificationId });
  await invoke(window, "save_specification_automatic_edit_approval", {
    specification_id: specificationId,
    value: true,
    revision: activity.revision,
  });
}

/**
 * The thread's change cards in order: the text of each header (title, state, counts), whether it is
 * folded to one line, how many files it shows (its file rows, or one for a single file whose lines
 * show directly under the title) and the labels of its buttons.
 */
export const changeCards = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} .proposal-card`)})].map((card) => {
    const header = card.querySelector(".change-card-header");
    return {
      header: header?.innerText.replace(/\\s+/g, " ").trim() ?? "",
      folded: card.querySelector(".change-card-folded") !== null,
      files: card.querySelectorAll(".change-card-file-row").length ||
        card.querySelectorAll(".change-card > .proposal-diff, .change-card > .change-card-lines").length,
      buttons: [...card.querySelectorAll("button")].map((button) => button.getAttribute("aria-label") ?? button.textContent.trim()),
    };
  })`);

/** Waits until the thread shows `count` change cards and `ready` accepts them; returns them. */
export const waitForCards = (window, count, ready, description) =>
  window.waitUntil(
    description,
    async () => {
      const cards = await changeCards(window);
      return cards.length === count && ready(cards) ? cards : null;
    },
    { timeout: 60_000 },
  );
