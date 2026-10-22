import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionAttachment } from "../../generated/bindings";
import { anchoredSpans, type MappedSpan, SourceSpanMap } from "./anchoredSpans";

function anchorWith(current: DiscussionAttachment): DiscussionAnchor {
  return {
    original: {
      relative_path: "design.md",
      original_revision: "a".repeat(64),
      range: { start: 0, end: 1 },
      kind: "Passage",
      selected_source: "the passage",
      context: { before: "", after: "" },
      original_file_identity: "file",
    },
    attachment_version: 1,
    current,
  };
}

const attachedAt = (start: number, end: number, revision = "r2", path = "design.md"): DiscussionAnchor =>
  anchorWith({
    Located: {
      Attached: {
        relative_path: path,
        revision,
        range: { start, end },
        lines: { first: 1, last: 1 },
        basis: "SameRevision",
      },
    },
  });

// Source: "Café list" (span 0, "é" is two bytes), "\n", "a \*b\*" rendered "a *b*" (span 1, transformed),
// then a diagram (span 2).
const spans: MappedSpan[] = [
  { start_utf8: 0, end_utf8: 10, text: "Café list", kind: "Text" },
  { start_utf8: 11, end_utf8: 18, text: "a *b*", kind: "Text" },
  { start_utf8: 19, end_utf8: 40, text: "graph TD", kind: "Diagram" },
];
const source = new SourceSpanMap("design.md", "r2", spans);

describe("anchoredSpans", () => {
  it("maps a passage's source bytes to UTF-16 offsets in the rendered text", () => {
    // "list" starts after "Café " (6 bytes, 5 UTF-16 units).
    expect(anchoredSpans([["c1", attachedAt(6, 10)]], source)).toEqual([
      {
        id: "c1",
        startSpan: 0,
        endSpan: 0,
        range: { startSpan: 0, startOffset: 5, endSpan: 0, endOffset: 9 },
      },
    ]);
  });

  it("spans every block a passage touches, widens transformed text and takes a diagram whole", () => {
    const anchored = anchoredSpans(
      [
        ["across", attachedAt(6, 25)],
        ["diagram", attachedAt(19, 40)],
      ],
      source,
    );
    expect(anchored).toEqual([
      {
        id: "across",
        startSpan: 0,
        endSpan: 2,
        range: { startSpan: 0, startOffset: 5, endSpan: 2, endOffset: 8 },
      },
      {
        id: "diagram",
        startSpan: 2,
        endSpan: 2,
        range: { startSpan: 2, startOffset: 0, endSpan: 2, endOffset: 0 },
      },
    ]);
  });

  it("leaves out passages the core did not verify in this revision of this file", () => {
    expect(
      anchoredSpans(
        [
          ["stale", attachedAt(0, 4, "older")],
          ["elsewhere", attachedAt(0, 4, "r2", "tasks.md")],
          ["empty", attachedAt(4, 4)],
          ["gap", attachedAt(10, 11)],
          ["unattached", anchorWith({ Located: { Unattached: "RemovedContent" } })],
        ],
        source,
      ),
    ).toEqual([]);
  });

  it("finds the same spans when the source map is not in source order", () => {
    const shuffled = new SourceSpanMap("design.md", "r2", [spans[1], spans[0], spans[2]] as MappedSpan[]);
    expect(
      anchoredSpans([["c1", attachedAt(6, 14)]], shuffled).map(({ startSpan, endSpan }) => [
        startSpan,
        endSpan,
      ]),
    ).toEqual([[0, 1]]);
  });
});

describe("SourceSpanMap.nearest", () => {
  const map = new SourceSpanMap("design.md", "r2", spans);

  it("takes the span after a byte that no span covers, else the last one before it", () => {
    expect(map.nearest(10)).toBe(1);
    expect(map.nearest(18)).toBe(2);
    expect(map.nearest(45)).toBe(2);
    expect(new SourceSpanMap("design.md", "r2", []).nearest(0)).toBeNull();
  });
});
