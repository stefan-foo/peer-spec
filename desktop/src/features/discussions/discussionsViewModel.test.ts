import { describe, expect, it } from "vitest";

import type { DiscussionSummary, Draft } from "../../generated/bindings";
import {
  discussionEntries,
  entryId,
  groupHeadingAt,
  inPlace,
  needsYouCountLabel,
  openDiscussionCount,
} from "./discussionsViewModel";

const summary = (id: string, overrides: Partial<DiscussionSummary> = {}): DiscussionSummary => ({
  id,
  specification_id: "s",
  project_id: null,
  scope: "Global",
  visibility: "Everyone",
  may_delete: true,
  title: id,
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  has_unread_agent_reply: false,
  last_activity_at: null,
  preview: null,
  starter: null,
  attention: null,
  group: "Recent",
  ...overrides,
});

const draft = (id: string, conversationId: string | null = null): Draft =>
  ({ id, conversation_id: conversationId, scope: "Global" }) as unknown as Draft;

describe("the one list", () => {
  it("lists Needs you, then unposted and open discussions, then Resolved, each discussion once", () => {
    const entries = discussionEntries(
      [summary("q", { attention: "Question", scope: "Inline" }), summary("q")],
      [summary("a"), summary("q"), summary("b", { scope: "Inline" })],
      [summary("r", { resolved: true }), summary("a")],
      [draft("d1"), draft("d2", "posted")],
    );
    expect(entries.map((entry) => `${entry.group}:${entryId(entry)}`)).toEqual([
      "needsYou:q",
      "open:draft:d1",
      "open:a",
      "open:b",
      "resolved:r",
    ]);
    expect(entries.map((_entry, index) => groupHeadingAt(entries, index))).toEqual([
      "Needs you",
      "Open",
      null,
      null,
      "Resolved",
    ]);
  });

  it("leaves Resolved out while it is not shown", () => {
    const entries = discussionEntries([], [summary("a"), summary("b")], null, []);
    expect(entries.map(entryId)).toEqual(["a", "b"]);
    expect(groupHeadingAt(entries, 0)).toBe("Open");
  });

  it("keeps the rows of the chosen place", () => {
    expect(inPlace("all", "Inline", "design.md", "requirements.md")).toBe(true);
    expect(inPlace("specification", "Global", null, "requirements.md")).toBe(true);
    expect(inPlace("specification", "Inline", "requirements.md", "requirements.md")).toBe(false);
    expect(inPlace("document", "Inline", "requirements.md", "requirements.md")).toBe(true);
    expect(inPlace("document", "Inline", "design.md", "requirements.md")).toBe(false);
    expect(inPlace("document", "Inline", null, null)).toBe(false);
    expect(inPlace("document", "Global", null, "requirements.md")).toBe(false);
  });

  it("counts what needs the person for the panel toggle", () => {
    expect(needsYouCountLabel(0, false)).toBeNull();
    expect(needsYouCountLabel(2, false)).toBe("2");
    expect(needsYouCountLabel(50, true)).toBe("50+");
  });

  it("counts the open discussions of the panel's title once each", () => {
    const needs = [summary("q"), summary("p")];
    expect(openDiscussionCount(needs, [summary("p"), summary("a")])).toBe(3);
    expect(openDiscussionCount([], [])).toBe(0);
  });
});
