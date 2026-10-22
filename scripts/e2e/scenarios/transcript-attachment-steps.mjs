// Steps for scenarios that send messages with attachments without the composer's attachment controls:
// the files are added to a draft through the host command (`add_draft_attachment`, a raw-bytes call framed as
// `ipc/attachments.ts` frames it) and the draft is submitted through the core, as the composer's Send does.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";

/**
 * Adds one generated file to the draft (`{ id, revision }`) and returns the draft at its new revision.
 * `spec` is `{ name, kind: "png", width, height, hue, label }` (a picture drawn on a canvas in the page, so
 * the file is a real PNG whose size the core reads) or `{ name, kind: "bytes", bytes: [...] }`.
 */
export async function addAttachment(window, draft, spec) {
  return window.evaluate(`(async () => {
    const spec = ${JSON.stringify(spec)};
    let content;
    if (spec.kind === "png") {
      const canvas = document.createElement("canvas");
      canvas.width = spec.width;
      canvas.height = spec.height;
      const context = canvas.getContext("2d");
      const gradient = context.createLinearGradient(0, 0, spec.width, spec.height);
      gradient.addColorStop(0, "hsl(" + spec.hue + ", 70%, 62%)");
      gradient.addColorStop(1, "hsl(" + (spec.hue + 50) + ", 65%, 38%)");
      context.fillStyle = gradient;
      context.fillRect(0, 0, spec.width, spec.height);
      context.fillStyle = "rgba(255, 255, 255, 0.9)";
      context.fillRect(0, 0, spec.width, Math.round(spec.height * 0.14));
      context.fillStyle = "rgba(0, 0, 0, 0.25)";
      context.fillRect(Math.round(spec.width * 0.08), Math.round(spec.height * 0.3), Math.round(spec.width * 0.5), Math.round(spec.height * 0.08));
      context.fillRect(Math.round(spec.width * 0.08), Math.round(spec.height * 0.45), Math.round(spec.width * 0.34), Math.round(spec.height * 0.08));
      context.fillStyle = "#ffffff";
      context.font = "bold " + Math.round(spec.height * 0.38) + "px sans-serif";
      context.textAlign = "right";
      context.fillText(spec.label, spec.width - Math.round(spec.width * 0.06), spec.height - Math.round(spec.height * 0.1));
      content = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    } else {
      content = new Blob([new Uint8Array(spec.bytes)]);
    }
    const draft = ${JSON.stringify({ id: draft.id, revision: draft.revision })};
    const json = new TextEncoder().encode(JSON.stringify({ draft_id: draft.id, expected_revision: draft.revision, name: spec.name }));
    const length = new Uint8Array(4);
    new DataView(length.buffer).setUint32(0, json.byteLength);
    const body = await new Blob([length, json, content]).arrayBuffer();
    try {
      return await window.__TAURI_INTERNALS__.invoke("add_draft_attachment", body);
    } catch (error) {
      throw new Error("add_draft_attachment " + spec.name + ": " + (typeof error === "string" ? error : JSON.stringify(error)));
    }
  })()`);
}

/** The bytes of a file the core reads as text. */
export const textBytes = (text) => [...Buffer.from(text, "utf8")];

/** The bytes of a file the core reads as a PDF (its header), padded to `size`. */
export const pdfBytes = (size) => [...Buffer.from("%PDF-1.4\n"), ...new Array(Math.max(0, size - 9)).fill(32)];

/** Bytes the core reads as an unknown binary file (a NUL byte), `size` long. */
export const binaryBytes = (size) => [0, 1, 2, 3, ...new Array(Math.max(0, size - 4)).fill(7)];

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
 * Intercepts the page's IPC request for `open_attachment` (which would start the system's application for the
 * file) and answers it as a success: the app's IPC is a `fetch` to `ipc.localhost/<command>` whose body is
 * encrypted by Tauri's isolation, so the recorder counts the calls (`window.__openedAttachments`) and cannot read
 * which attachment they named. Every other request passes through.
 */
export async function recordAttachmentOpening(window) {
  const installed = await window.evaluate(`(() => {
    const original = window.fetch;
    window.__openedAttachments = [];
    window.fetch = function (input, init) {
      const url = String(input && input.url ? input.url : input);
      if (!url.endsWith("/open_attachment")) return original.call(window, input, init);
      window.__openedAttachments.push({ url });
      return Promise.resolve(new Response("null", { status: 200, headers: { "Tauri-Response": "ok", "Content-Type": "application/json" } }));
    };
    return window.fetch !== original ? "ok" : "fetch could not be replaced";
  })()`);
  // Without the recorder a click would start the system's application for the file.
  if (installed !== "ok") throw new StepFailure(`The open_attachment recorder was not installed: ${installed}.`);
}

/** The recorded `open_attachment` calls so far. */
export const openedAttachments = (window) => window.evaluate("window.__openedAttachments");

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
