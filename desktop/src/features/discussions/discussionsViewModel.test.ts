import { describe, expect, it } from "vitest";

import type { DiscussionSummary, Draft } from "../../generated/bindings";
import {
  type SpecificationViews,
  discussionEntries,
  discussionsLayout,
  entryId,
  firstEntryId,
  groupHeadingAt,
  needsYouCountLabel,
  toggledView,
  viewOf,
  withView,
} from "./discussionsViewModel";

const summary = (id: string, overrides: Partial<DiscussionSummary> = {}): DiscussionSummary => ({
  id,
  specification_id: "s",
  project_id: null,
  scope: "Global",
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
  attention: null,
  group: "Recent",
  ...overrides,
});

const draft = (id: string, conversationId: string | null = null): Draft =>
  ({ id, conversation_id: conversationId, scope: "Global" }) as unknown as Draft;

describe("the two views of a specification", () => {
  it("shows Document until a specification is switched, and toggling twice returns to it", () => {
    const none: SpecificationViews = new Map();
    expect(viewOf(none, "s1")).toBe("document");
    expect(viewOf(none, null)).toBe("document");
    const once = withView(none, "s1", toggledView(viewOf(none, "s1")));
    expect(viewOf(once, "s1")).toBe("discussions");
    const twice = withView(once, "s1", toggledView(viewOf(once, "s1")));
    expect(viewOf(twice, "s1")).toBe("document");
  });

  it("keeps each specification's view apart, and keeps the map when nothing changes", () => {
    const views = withView(new Map(), "s1", "discussions");
    expect(viewOf(views, "s2")).toBe("document");
    expect(withView(views, "s1", "discussions")).toBe(views);
    expect(viewOf(withView(views, "s2", "discussions"), "s1")).toBe("discussions");
  });
});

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

  it("leaves Resolved out while it is not shown and selects the first row when none is", () => {
    const entries = discussionEntries([], [summary("a"), summary("b")], null, []);
    expect(entries.map(entryId)).toEqual(["a", "b"]);
    expect(groupHeadingAt(entries, 0)).toBe("Open");
    expect(firstEntryId(entries)).toBe("a");
    expect(firstEntryId([])).toBeNull();
  });

  it("counts what needs the person for the Discussions tab", () => {
    expect(needsYouCountLabel(0, false)).toBeNull();
    expect(needsYouCountLabel(2, false)).toBe("2");
    expect(needsYouCountLabel(50, true)).toBe("50+");
  });
});

describe("the layout for the content width", () => {
  it("is one column below 760 px and never needs the sidebar to give way", () => {
    expect(discussionsLayout(619)).toEqual({ kind: "single" });
    expect(discussionsLayout(759)).toEqual({ kind: "single" });
    expect(discussionsLayout(760)).toEqual({ kind: "split", listWidth: 300 });
    expect(discussionsLayout(919)).toEqual({ kind: "split", listWidth: 300 });
    expect(discussionsLayout(1219)).toEqual({ kind: "split", listWidth: 340 });
  });
});
