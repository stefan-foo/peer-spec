import { replyLimitReason } from "../composer/excerptReplies";

/** One action of the bar over a selection in a message: offered, or offered but disabled with its reason. */
export type SelectionOffer = { enabled: true } | { enabled: false; reason: string };

/** What the bar over a selection in a message offers; absent where nothing is. */
export interface SelectionOffers {
  reply: SelectionOffer;
  /** `null` where a side chat cannot be started: inside a side chat, or without the right to start discussions. */
  sideChat: SelectionOffer | null;
}

/** Why both actions are disabled for a selection longer than an excerpt may be (REQ-249.3). */
export const tooLongReason = "Select less text to reply";

/**
 * What the bar offers for a selection in a posted message (SPEC-033 REQ-249):
 * nothing for a reader who may not write in the discussion, **Reply** alone for one who may write but
 * not start discussions, and inside a side chat (D9); both actions are disabled with the reason for
 * a selection that is too long, and Reply alone once the message holds `chips` excerpt replies at the most.
 */
export function selectionOffers({
  canWrite,
  canStartSideChat,
  inSideChat,
  tooLong,
  chips,
}: {
  canWrite: boolean;
  canStartSideChat: boolean;
  inSideChat: boolean;
  tooLong: boolean;
  chips: number;
}): SelectionOffers | null {
  if (!canWrite) return null;
  const limit = replyLimitReason(chips);
  const reply: SelectionOffer = tooLong
    ? { enabled: false, reason: tooLongReason }
    : limit === null
      ? { enabled: true }
      : { enabled: false, reason: limit };
  const sideChat: SelectionOffer | null =
    inSideChat || !canStartSideChat
      ? null
      : tooLong
        ? { enabled: false, reason: tooLongReason }
        : { enabled: true };
  return { reply, sideChat };
}
