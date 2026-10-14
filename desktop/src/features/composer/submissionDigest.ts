import type { SubmitMode } from "../../generated/bindings";

/**
 * The content digest a composer sends with a submission's retry identity (`submit_and_act`).
 *
 * The core stores it beside the receipt and refuses the same `submission_id` with another digest,
 * so a retry that carries other text or another mode can never be mistaken for the original. The core treats the digest as opaque; this encoding is the
 * interface's own and follows the native app's: SHA-256, lowercase hex, of the exact submitted
 * body and the mode, every field length-prefixed so one never runs into the next.
 */
export async function submissionDigest(body: string, mode: SubmitMode): Promise<string> {
  const encoder = new TextEncoder();
  const parts: Uint8Array[] = [];
  const append = (field: string): void => {
    const bytes = encoder.encode(field);
    const length = new Uint8Array(8);
    new DataView(length.buffer).setBigUint64(0, BigInt(bytes.length), false);
    parts.push(length, bytes);
  };
  append(body);
  append(mode.toLowerCase());
  const input = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    input.set(part, offset);
    offset += part.length;
  }
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", input));
  return Array.from(hash, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
