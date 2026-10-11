import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import { discussionPins, type PinDocument } from "./discussionPins";

function anchorAt(start: number, end: number, revision = "r2"): DiscussionAnchor {
  return {
    original: {
      relative_path: "design.md",
      original_revision: "a".repeat(64),
      range: { start, end },
      kind: "Passage",
      selected_source: "the passage",
      context: { before: "", after: "" },
      original_file_identity: "file",
    },
    attachment_version: 1,
    current: {
      Located: {
        Attached: {
          relative_path: "design.md",
          revision,
          range: { start, end },
          lines: { first: 1, last: 1 },
          basis: "SameRevision",
        },
      },
    },
  };
}

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Inline",
  title: "Paging",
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

// Source: "Café list" (span 0, "é" is two bytes), "\n", "a \*b\*" rendered "a *b*" (span 1, transformed),
// then a diagram (span 2).
const document: PinDocument = {
  relativePath: "design.md",
  revision: "r2",
  spans: [
    { start_utf8: 0, end_utf8: 10, text: "Café list", kind: "Text" },
    { start_utf8: 11, end_utf8: 18, text: "a *b*", kind: "Text" },
    { start_utf8: 19, end_utf8: 40, text: "graph TD", kind: "Diagram" },
  ],
};

describe("discussionPins", () => {
  it("maps a passage's source bytes to UTF-16 offsets in the rendered text", () => {
    // "list" starts after "Café " (6 bytes, 5 UTF-16 units).
    const pins = discussionPins([{ id: "c1", anchor: anchorAt(6, 10), summary: summary({}) }], document);
    expect(pins).toEqual([
      {
        markerID: "c1",
        range: { startSpan: 0, startOffset: 5, endSpan: 0, endOffset: 9 },
        label: "Paging",
        initials: null,
        state: "open",
      },
    ]);
  });

  it("widens an endpoint inside transformed text to its span, and pins a diagram whole", () => {
    const pins = discussionPins(
      [
        { id: "across", anchor: anchorAt(6, 14), summary: summary({ group: "NeedsInput" }) },
        { id: "diagram", anchor: anchorAt(19, 40), summary: summary({ group: "ReadyForReview" }) },
        { id: "draft", anchor: anchorAt(0, 3), summary: null },
      ],
      document,
    );
    expect(pins.map(({ markerID, range, state, label }) => ({ markerID, range, state, label }))).toEqual([
      {
        markerID: "across",
        range: { startSpan: 0, startOffset: 5, endSpan: 1, endOffset: 5 },
        state: "needsYou",
        label: "Paging",
      },
      {
        markerID: "diagram",
        range: { startSpan: 2, startOffset: 0, endSpan: 2, endOffset: 0 },
        state: "review",
        label: "Paging",
      },
      {
        markerID: "draft",
        range: { startSpan: 0, startOffset: 0, endSpan: 0, endOffset: 3 },
        state: "draft",
        label: "Draft discussion",
      },
    ]);
  });

  it("leaves out resolved discussions and passages not in this revision", () => {
    const pins = discussionPins(
      [
        { id: "resolved", anchor: anchorAt(0, 4), summary: summary({ resolved: true, group: null }) },
        { id: "stale", anchor: anchorAt(0, 4, "older"), summary: summary({}) },
      ],
      document,
    );
    expect(pins).toEqual([]);
  });
});
