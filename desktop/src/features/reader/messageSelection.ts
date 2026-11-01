/**
 * The person's text selection inside one posted message of a discussion transcript (SPEC-033 REQ-249),
 * as the renderer reports it (`messageSelection`). The core has checked each payload against the
 * renderer protocol; this module reads it into a type. The bar that offers Reply and Start a side chat
 * is placed at its rectangle in the scroll content, like the document's selection bar.
 */
import { field, parseRect, type TargetRect } from "./commentTarget";

/** A selection that lies in the body of one posted message. */
export interface MessageSelection {
  /** The message the selection is in. */
  messageId: string;
  /** The selection's text with white space collapsed; `null` when it is too long. */
  excerpt: string | null;
  /** The selection has more characters than an excerpt may; Reply and Start a side chat are then disabled. */
  tooLong: boolean;
  /** `null` when the frame could not measure the selection. */
  rect: TargetRect | null;
}

/**
 * The selection a `messageSelection` payload names: `null` when no selection of one message body
 * exists any more, `undefined` when it is not a payload of that message.
 */
export function parseMessageSelection(
  payload: unknown,
  frame: { width: number; height: number },
): MessageSelection | null | undefined {
  const messageId = field(payload, "messageID");
  const excerpt = field(payload, "excerpt");
  const tooLong = field(payload, "tooLong");
  if (typeof tooLong !== "boolean") return undefined;
  if (messageId === null || messageId === undefined) return null;
  if (typeof messageId !== "string") return undefined;
  if (excerpt !== null && typeof excerpt !== "string") return undefined;
  return {
    messageId,
    excerpt: tooLong ? null : (excerpt ?? null),
    tooLong,
    rect: parseRect(field(payload, "geometry"), frame),
  };
}
