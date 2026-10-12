import type { BellPage, DiscussionInboxPage, DiscussionInboxRow, ReadTarget } from "../../generated/bindings";

/**
 * Toolbar presentation of core counts; attention takes precedence over working. `text` is the
 * status in words (the accessible name), `needsYou` and `running` the two segments the button shows
 * (as words or, when the title bar is short, as their numbers alone).
 */
export function agentStatusModel(attentionCount: number, workingCount: number) {
  const text = [
    ...(attentionCount > 0 ? [`${String(attentionCount)} need you`] : []),
    ...(workingCount > 0 ? [`${String(workingCount)} running`] : []),
  ].join(" · ");
  if (attentionCount > 0)
    return {
      kind: "needs-you",
      text,
      needsYou: attentionCount,
      running: workingCount,
    } as const;
  if (workingCount > 0) return { kind: "working", text, needsYou: 0, running: workingCount } as const;
  return { kind: "idle", text: null, needsYou: 0, running: 0 } as const;
}

/**
 * Sections preserve the core's row order and exclusive groups; no attention is derived here. Needs
 * you holds the questions and the reviews together (the prototype's Agent work groups): the core
 * orders NeedsInput before ReadyForReview. Done today is not offered: the inbox reads carry no run
 * completion time.
 */
export function agentStatusSections(inbox: DiscussionInboxPage, bell: BellPage) {
  return {
    needsYou: inbox.items.filter(
      ({ discussion }) => discussion.group === "NeedsInput" || discussion.group === "ReadyForReview",
    ),
    working: inbox.items.filter(({ discussion }) => discussion.group === "Working"),
    replies: bell.items.filter(
      ({ discussion }) =>
        discussion.has_unread_agent_reply &&
        discussion.group !== "NeedsInput" &&
        discussion.group !== "ReadyForReview",
    ),
  };
}

/** Marking replies uses all displayed unread agent rows, including those in Needs you. */
export function replyReadTargets(items: readonly DiscussionInboxRow[]): ReadTarget[] {
  return items
    .filter(({ discussion }) => discussion.has_unread_agent_reply)
    .map(({ discussion }) => ({
      conversation_id: discussion.id,
      message_version: discussion.message_version,
    }));
}
