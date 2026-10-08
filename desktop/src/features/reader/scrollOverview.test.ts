import { describe, expect, it } from "vitest";
import type { DiscussionAnchor } from "../../generated/bindings";
import { discussionEndSpans, parseScrollOverview } from "./scrollOverview";

describe("verified overview passages", () => {
  it("spans to the last overlapping source span and omits stale, wrong-file and unattached passages", () => {
    const anchor: DiscussionAnchor = {
      original: {
        relative_path: "requirements.md",
        original_revision: "r1",
        range: { start: 5, end: 25 },
        kind: "Passage",
        selected_source: "passage",
        context: { before: "", after: "" },
        original_file_identity: "file",
      },
      attachment_version: 1,
      current: {
        Located: {
          Attached: {
            relative_path: "requirements.md",
            revision: "r1",
            range: { start: 5, end: 25 },
            lines: { first: 1, last: 3 },
            basis: "SameRevision",
          },
        },
      },
    };
    const anchors = new Map([["c1", anchor]]);
    const document = {
      relativePath: "requirements.md",
      revision: "r1",
      spans: [
        { start_utf8: 0, end_utf8: 10 },
        { start_utf8: 10, end_utf8: 20 },
        { start_utf8: 20, end_utf8: 30 },
      ],
    };
    expect(discussionEndSpans(anchors, document)).toEqual({ c1: 2 });
    expect(discussionEndSpans(anchors, { ...document, revision: "r2" })).toEqual({});
    expect(discussionEndSpans(anchors, { ...document, relativePath: "design.md" })).toEqual({});
    anchors.set("c1", { ...anchor, current: { Located: { Unattached: "RemovedContent" } } });
    expect(discussionEndSpans(anchors, document)).toEqual({});
  });
  it("rejects invalid geometry while preserving renderer generation and measured fractions", () => {
    const report = { generation: "3", height: 1000, markers: { c1: { start: 0.1, end: 0.4 } } };
    expect(parseScrollOverview(report)).toEqual(report);
    expect(parseScrollOverview({ ...report, height: 0 })).toBeNull();
    expect(parseScrollOverview({ ...report, markers: { c1: { start: 0.8, end: 0.4 } } })).toBeNull();
  });
});
