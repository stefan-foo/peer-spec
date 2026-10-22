// Steps for scenarios that send messages with attachments without the composer's attachment controls:
// the files are added to a draft through the host command (`add_draft_attachment`, a raw-bytes call framed as
// `ipc/attachments.ts` frames it) and the draft is submitted through the core, as the composer's Send does.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { uploadFrame } from "./attachment-steps.mjs";
import { invoke } from "./fake-provider.mjs";

/**
 * Adds one file `{ name, bytes }` (`bytes` a Buffer) to the draft (`{ id, revision }`) and returns the draft at its
 * new revision.
 */
export async function addAttachment(window, draft, { name, bytes }) {
  const frame = uploadFrame({ draft_id: draft.id, expected_revision: draft.revision, name }, bytes);
  return window.evaluate(`(async () => {
    const body = Uint8Array.from(atob(${JSON.stringify(frame.toString("base64"))}), (character) => character.charCodeAt(0));
    try {
      return await window.__TAURI_INTERNALS__.invoke("add_draft_attachment", body.buffer);
    } catch (error) {
      throw new Error("add_draft_attachment " + ${JSON.stringify(name)} + ": " + (typeof error === "string" ? error : JSON.stringify(error)));
    }
  })()`);
}

/** The bytes of a file the core reads as text. */
export const textBytes = (text) => Buffer.from(text, "utf8");

/** Bytes the core reads as an unknown binary file (a NUL byte), `size` long. */
export const binaryBytes = (size) => Buffer.concat([Buffer.from([0, 1, 2, 3]), Buffer.alloc(Math.max(0, size - 4), 7)]);

/**
 * Sends `body` with the generated `attachments` as a Note/Chat message through the core and returns the receipt:
 * a new discussion of the specification, or a reply in the discussion `conversationId` names.
 */
export async function sendWithAttachments(window, specificationId, body, attachments, conversationId = null) {
  let draft = conversationId === null
    ? await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() })
    : await invoke(window, "start_reply_draft", { conversation_id: conversationId, draft_id: randomUUID() });
  for (const spec of attachments) draft = await addAttachment(window, draft, spec);
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  if (draft.attachments.length !== attachments.length) {
    throw new StepFailure(`The draft lists ${String(draft.attachments.length)} attachments; expected ${String(attachments.length)}.`);
  }
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "chat" } } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "chat" }, answer_only: false, choice: null, refinement_id: null } });
}

/**
 * The window-coordinate rectangle of the `index`th element matching `selector` in the frame, after the content
 * surface's scroller was moved to show it.
 */
export async function frameRect(window, frameSelector, selector, index = 0) {
  const inFrame = () =>
    window.evaluateInFrame(frameSelector, `(() => {
      const element = document.querySelectorAll(${JSON.stringify(selector)})[${String(index)}];
      if (element === undefined) return null;
      const rect = element.getBoundingClientRect();
      return { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
    })()`);
  const first = await inFrame();
  if (first === null) throw new StepFailure(`No ${selector} #${String(index)} in ${frameSelector}.`);
  await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(frameSelector)});
    const scroller = frame.closest(".content-surface-scroller");
    if (scroller === null) return;
    const bounds = scroller.getBoundingClientRect();
    const top = frame.getBoundingClientRect().top + ${String(first.top)};
    if (top < bounds.top + 16 || top + ${String(first.height)} > bounds.bottom - 40) {
      scroller.scrollTop += top - bounds.top - (bounds.height - ${String(first.height)}) / 2;
    }
  })()`);
  await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))");
  const rect = await inFrame();
  const origin = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(frameSelector)}).getBoundingClientRect();
    return { left: rect.left, top: rect.top };
  })()`);
  return { x: origin.left + rect.left, y: origin.top + rect.top, width: rect.width, height: rect.height };
}

/** Clicks the middle of the `index`th `selector` of the frame with the real mouse. */
export async function clickInFrame(window, frameSelector, selector, index = 0) {
  const rect = await frameRect(window, frameSelector, selector, index);
  await window.clickAt(rect.x + rect.width / 2, rect.y + rect.height / 2);
}
