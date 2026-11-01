import type { ComposerRecipient, ExcerptReply } from "../../generated/bindings";

/**
 * The content digest a composer sends with a submission's retry identity (`submit_and_act`).
 *
 * The core stores it beside the receipt and refuses the same `submission_id` with another digest,
 * so a retry that carries other text, another recipient or other files can never be mistaken for the
 * original. The core treats the digest as opaque; this encoding is the
 * interface's own: SHA-256, lowercase hex, of the exact submitted body, the recipient, `/ask` and the
 * digests of the attached files in order, every field length-prefixed so one never runs into the next.
 */
export async function submissionDigest(
  body: string,
  to: ComposerRecipient,
  answerOnly: boolean,
  attachmentDigests: readonly string[] = [],
  excerptReplies: readonly ExcerptReply[] = [],
): Promise<string> {
  const encoder = new TextEncoder();
  const parts: Uint8Array[] = [];
  const append = (field: string): void => {
    const bytes = encoder.encode(field);
    const length = new Uint8Array(8);
    new DataView(length.buffer).setBigUint64(0, BigInt(bytes.length), false);
    parts.push(length, bytes);
  };
  append(body);
  append(to.kind === "person_agent" ? `person_agent:${to.person_id}` : to.kind);
  append(answerOnly ? "answer_only" : "");
  append(String(attachmentDigests.length));
  for (const digest of attachmentDigests) append(digest);
  // Chips join the digest only when there are some, so a message without them keeps its earlier digest.
  if (excerptReplies.length > 0) {
    append(String(excerptReplies.length));
    for (const reply of excerptReplies) {
      append(reply.source_message_id);
      append(reply.excerpt);
      append(reply.note);
    }
  }
  const input = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    input.set(part, offset);
    offset += part.length;
  }
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", input));
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
