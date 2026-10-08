import type { BellPage, DiscussionInboxPage, DiscussionInboxRow, ReadTarget } from "../../generated/bindings";

/** Toolbar presentation of core counts; attention takes precedence over working. */
export function agentStatusModel(attentionCount: number, workingCount: number) {
  if (attentionCount > 0) return { kind: "needs-you", text: `${String(attentionCount)} need you` } as const;
  if (workingCount > 0)
    return {
      kind: "working",
      text: workingCount > 1 ? `Working (${String(workingCount)})` : "Working",
    } as const;
  return { kind: "idle", text: null } as const;
}

/** Sections preserve the core's row order and exclusive groups; no attention is derived here. */
export function agentStatusSections(inbox: DiscussionInboxPage, bell: BellPage) {
  return {
    needsYou: bell.items.filter(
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
