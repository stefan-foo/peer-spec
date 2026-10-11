import { describe, expect, it } from "vitest";

import type { BellPage, DiscussionInboxPage, DiscussionInboxRow } from "../../generated/bindings";
import { agentStatusModel, agentStatusSections, replyReadTargets } from "./agentStatusModel";

const row = (
  id: string,
  group: DiscussionInboxRow["discussion"]["group"],
  unread = false,
): DiscussionInboxRow => ({
  project_id: null,
  project_title: null,
  specification_id: "s",
  specification_title: "Specification",
  discussion: {
    id,
    specification_id: "s",
    project_id: null,
    scope: "Global",
    title: id,
    ordinal: 1,
    message_version: 7,
    resolution_version: 0,
    read_message_version: unread ? 6 : 7,
    resolved: false,
    latest_message_ordinal: 1,
    is_unread: unread,
    has_unread_agent_reply: unread,
    last_activity_at: null,
    preview: null,
    attention: null,
    group,
  },
});
const inbox = (items: DiscussionInboxRow[]): DiscussionInboxPage => ({
  items,
  counts: { needs_input: 3, ready_for_review: 4, working: 9, unread: 2, recent: 1 },
  waiting_for_you_count: 7,
  has_more: true,
  next_cursor: "opaque",
});

describe("one agent status from core fields", () => {
  it("is quiet when idle, words one or several working discussions, and gives attention precedence", () => {
    expect(agentStatusModel(0, 0)).toEqual({ kind: "idle", text: null, count: null });
    expect(agentStatusModel(0, 1)).toEqual({ kind: "working", text: "Working", count: 1 });
    expect(agentStatusModel(0, 9)).toEqual({ kind: "working", text: "Working (9)", count: 9 });
    expect(agentStatusModel(7, 9)).toEqual({ kind: "needs-you", text: "7 need you", count: 7 });
  });
  it("uses whole-inbox core counts even when the shown page is empty", () => {
    const page = inbox([]);
    const bell: BellPage = { items: [], attention_count: 7 };
    expect(agentStatusModel(bell.attention_count, page.counts.working).text).toBe("7 need you");
    expect(agentStatusModel(0, page.counts.working).text).toBe("Working (9)");
  });
  it("uses exclusive core groups and keeps row order, with attention not repeated as a reply", () => {
    const needs = row("question", "NeedsInput", true);
    const review = row("review", "ReadyForReview");
    const working = row("working", "Working");
    const reply = row("reply", "Unread", true);
    const human = row("human", "Unread");
    human.discussion.is_unread = true;
    const sections = agentStatusSections(inbox([needs, review, working, reply, human]), {
      items: [needs, review, reply],
      attention_count: 2,
    });
    expect(sections).toEqual({ needsYou: [needs, review], working: [working], replies: [reply] });
  });
  it("acknowledges displayed agent reply versions, including a question, never unread human messages", () => {
    expect(
      replyReadTargets([
        row("question", "NeedsInput", true),
        row("reply", "Unread", true),
        row("human", "Unread"),
      ]),
    ).toEqual([
      { conversation_id: "question", message_version: 7 },
      { conversation_id: "reply", message_version: 7 },
    ]);
  });
});
