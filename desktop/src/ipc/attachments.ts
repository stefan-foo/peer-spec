import { convertFileSrc } from "@tauri-apps/api/core";

import type { Draft } from "../generated/bindings";
import { call, callWithBytes } from "./host";

/*
 * Composer attachments (host commands in `commands/attachments.rs`).
 *
 * File bytes cross the boundary as raw bytes, not JSON. A raw call has no named arguments, so the
 * body is a frame: a 4-byte big-endian length N, a UTF-8 JSON header of N bytes, then the payload.
 * Tauri's Isolation pattern encrypts a binary body like any other and the host reads it unchanged.
 */

const lengthBytes = 4;

/** A frame of `header` followed by `payload`. */
async function frame(header: unknown, payload: Blob): Promise<ArrayBuffer> {
  const json = new TextEncoder().encode(JSON.stringify(header));
  const length = new Uint8Array(lengthBytes);
  new DataView(length.buffer).setUint32(0, json.byteLength);
  return new Blob([length, json, payload]).arrayBuffer();
}

/** The header and payload of a frame the host answered. */
function unframe(body: ArrayBuffer): { header: unknown; payload: Uint8Array } {
  const length = new DataView(body).getUint32(0);
  const header: unknown = JSON.parse(new TextDecoder().decode(new Uint8Array(body, lengthBytes, length)));
  return { header, payload: new Uint8Array(body, lengthBytes + length) };
}

/**
 * `add_draft_attachment`: adds one file to the draft's attachments when `expectedRevision` is still
 * its head, and returns the draft at its new revision with the attachment listed. The core detects
 * the type from the bytes and refuses (`limit`, `invalid_input`) what is too large, damaged or
 * nameless; a stale revision conflicts. `name` is the file's name as the system gave it.
 */
export async function addDraftAttachment(
  draftId: string,
  expectedRevision: number,
  name: string,
  content: Blob,
): Promise<Draft> {
  const body = await frame({ draft_id: draftId, expected_revision: expectedRevision, name }, content);
  return callWithBytes("add_draft_attachment", body);
}

/** `remove_draft_attachment`: takes an attachment off the draft at its head revision; returns the new revision. */
export function removeDraftAttachment(
  draftId: string,
  expectedRevision: number,
  attachmentId: string,
): Promise<Draft> {
  return call("remove_draft_attachment", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    attachment_id: attachmentId,
  });
}

/**
 * The URL the main window loads an attachment's bytes from (an `img` source). The host serves only
 * digests that a message, a follow-up or a draft's head revision references, with the stored media
 * type; anything else is a 404. The shape is `<asset origin>/attachment/<digest>`: the runtime
 * decides the origin, and the path keeps its slash (`convertFileSrc` would encode it).
 */
export function attachmentUrl(digest: string): string {
  return `${convertFileSrc("attachment", "peerspec-asset")}/${digest}`;
}

/**
 * `read_attachment_bytes`: the bytes of an attachment, for putting an image on the clipboard (the
 * main window's policy allows no `fetch`). Same reference rule as {@link attachmentUrl}.
 */
export function readAttachmentBytes(digest: string): Promise<ArrayBuffer> {
  return call("read_attachment_bytes", { digest });
}

/**
 * `open_attachment`: opens the attachment in the system's default application from a temporary
 * copy named `name` (the attachment's name as listed). A file type that runs programs is shown in
 * the file manager instead.
 */
export function openAttachment(digest: string, name: string): Promise<null> {
  return call("open_attachment", { digest, name });
}

/** A file chosen in the native dialog. */
export interface PickedFile {
  name: string;
  bytes: Uint8Array;
}

/**
 * `pick_attachment_files`: the fallback for a window that cannot open the web file dialog. Shows
 * the native dialog and answers the chosen files; an empty list when the person cancelled. The host
 * refuses a choice over the attachment limits (`limit`) before reading any file.
 */
export async function pickAttachmentFiles(): Promise<PickedFile[]> {
  const { header, payload } = unframe(await call<ArrayBuffer>("pick_attachment_files", {}));
  if (!Array.isArray(header)) {
    throw new Error("The host answered the file dialog with a damaged list.");
  }
  let offset = 0;
  return header.map((entry: unknown) => {
    const { name, size } = entry as { name: string; size: number };
    const bytes = payload.subarray(offset, offset + size);
    offset += size;
    return { name, bytes };
  });
}

/** What the content frame's `openAttachment` message asks for: the preview of image `index` of a message. */
export interface OpenAttachmentRequest {
  messageId: string;
  index: number;
}

/**
 * The request in the payload of a content frame `renderer message` named `openAttachment`, after
 * the core accepted it (`check_frame_message`); `null` for a payload that does not have its shape.
 * `index` counts the message's attachments in the order the message lists them.
 */
export function parseOpenAttachment(payload: unknown): OpenAttachmentRequest | null {
  if (typeof payload !== "object" || payload === null) return null;
  const { messageID, index } = payload as Record<string, unknown>;
  return typeof messageID === "string" && typeof index === "number" && Number.isSafeInteger(index) && index >= 0
    ? { messageId: messageID, index }
    : null;
}
