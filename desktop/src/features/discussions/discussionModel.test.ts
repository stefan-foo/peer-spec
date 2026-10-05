import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionAttachment, DiscussionSummary } from "../../generated/bindings";
import { attachmentOf, discussionMarkers, rowStatus, unattachedReasonText } from "./discussionModel";

function anchorWith(current: DiscussionAttachment): DiscussionAnchor {
  return {
    original: {
      relative_path: "design.md",
      original_revision: "a".repeat(64),
      range: { start: 10, end: 20 },
      kind: "Passage",
      selected_source: "the passage",
      context: { before: "", after: "" },
      original_file_identity: "file",
    },
    attachment_version: 1,
    current,
  };
}

const attachedAt = (start: number, end: number, revision = "r2"): DiscussionAttachment => ({
  Located: {
    Attached: { relative_path: "design.md", revision, range: { start, end }, basis: "SameRevision" },
  },
});

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  scope: "Inline",
  title: "t",
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  ...overrides,
});

describe("discussion rows", () => {
  it("joins what the core reported into the status line", () => {
    expect(rowStatus(summary({ scope: "Global" }), undefined)).toBe("Open");
    expect(
      rowStatus(summary({ resolved: true, is_unread: true }), attachmentOf(anchorWith(attachedAt(0, 1)))),
    ).toBe("Resolved · Unread · Attached");
    expect(
      rowStatus(
        summary({}),
        attachmentOf(anchorWith({ Located: { Unattached: { DuplicateMatch: { occurrences: 3 } } } })),
      ),
    ).toBe("Open · Unattached");
    expect(rowStatus(summary({}), attachmentOf(anchorWith({ SourceUnavailable: "gone" })))).toBe(
      "Open · Source unavailable",
    );
  });

  it("words the core's reasons a passage is not attached", () => {
    expect(unattachedReasonText({ DuplicateMatch: { occurrences: 2 } })).toBe(
      "the discussed text now appears 2 times",
    );
    expect(unattachedReasonText("RemovedContent")).toBe("the discussed text was removed");
  });
});

describe("discussionMarkers", () => {
  const spans = [
    { start_utf8: 0, end_utf8: 9 },
    { start_utf8: 10, end_utf8: 30 },
    { start_utf8: 30, end_utf8: 50 },
  ];
  const document = { relativePath: "design.md", revision: "r2", spans };

  it("marks the first source span an attached passage touches", () => {
    const markers = discussionMarkers([["c1", anchorWith(attachedAt(25, 40))]], document);
    expect(markers).toEqual({ c1: 1 });
  });

  it("leaves out discussions the core did not verify in this revision of this file", () => {
    const stale = anchorWith(attachedAt(10, 20, "older"));
    const unattached = anchorWith({ Located: { Unattached: "RemovedContent" } });
    const empty = anchorWith(attachedAt(15, 15));
    const elsewhere = anchorWith({
      Located: {
        Attached: {
          relative_path: "tasks.md",
          revision: "r2",
          range: { start: 10, end: 20 },
          basis: "SameRevision",
        },
      },
    });
    expect(
      discussionMarkers(
        [
          ["stale", stale],
          ["unattached", unattached],
          ["empty", empty],
          ["elsewhere", elsewhere],
        ],
        document,
      ),
    ).toEqual({});
  });
});
