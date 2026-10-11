import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionAttachment, DiscussionSummary } from "../../generated/bindings";
import {
  activityTime,
  attachmentOf,
  attentionBadge,
  authorLabel,
  discussionMarkers,
  linesLabel,
  previewLine,
  rowLocation,
  rowSecondLine,
  rowStatus,
  unattachedReasonText,
} from "./discussionModel";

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

const attachedAt = (
  start: number,
  end: number,
  revision = "r2",
  lines = { first: 3, last: 3 },
): DiscussionAttachment => ({
  Located: {
    Attached: { relative_path: "design.md", revision, range: { start, end }, lines, basis: "SameRevision" },
  },
});

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Inline",
  title: "t",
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

describe("row details", () => {
  it("shows the preview after what is not the usual state, naming only the agent", () => {
    const fromAgent = {
      author: { Provider: { provider: "codex", model: "m" } },
      person: { id: "self", label: "", is_self: true },
      text: "Done",
    } as const;
    expect(rowSecondLine(summary({ scope: "Global", preview: fromAgent }), undefined, null)).toBe(
      "Codex: Done",
    );
    expect(
      rowSecondLine(
        summary({
          resolved: true,
          is_unread: true,
          preview: { author: "LocalHuman", person: { id: "self", label: "", is_self: true }, text: "Thanks" },
        }),
        attachmentOf(anchorWith(attachedAt(0, 1))),
        null,
      ),
    ).toBe("Resolved · Thanks");
    expect(rowSecondLine(summary({}), attachmentOf(anchorWith({ SourceUnavailable: "gone" })), null)).toBe(
      "Source unavailable · No messages",
    );
  });

  it("says where an inline discussion is: the file and lines the core located, else the file it began in", () => {
    const located = anchorWith(attachedAt(0, 1, "r2", { first: 21, last: 28 }));
    const location = (anchor: DiscussionAnchor | undefined) =>
      rowLocation(anchor, anchor === undefined ? undefined : attachmentOf(anchor));
    expect(location(located)).toBe("design.md · Lines 21–28");
    expect(location(anchorWith(attachedAt(0, 1)))).toBe("design.md · Line 3");
    expect(location(anchorWith({ Located: { Unattached: "RemovedContent" } }))).toBe("design.md");
    expect(location(undefined)).toBeNull();
    expect(linesLabel(4, 4)).toBe("Line 4");
    // The location sits between what is unusual and the newest message.
    expect(
      rowSecondLine(
        summary({
          resolved: true,
          preview: { author: "LocalHuman", person: { id: "self", label: "", is_self: true }, text: "Why?" },
        }),
        attachmentOf(located),
        location(located),
      ),
    ).toBe("Resolved · design.md · Lines 21–28 · Why?");
  });

  it("words each attention state with a short label", () => {
    expect(attentionBadge("Question").label).toBe("Question");
    expect(attentionBadge("Review").label).toBe("Review");
    expect(attentionBadge("RunFailed")).toMatchObject({ label: "Failed", tone: "error" });
    expect(attentionBadge("QueuePaused")).toMatchObject({ label: "Paused", tone: "warning" });
  });
});

describe("activity times", () => {
  const now = new Date(2026, 9, 6, 14, 30);
  const at = (date: Date) => activityTime(date.toISOString(), now)?.text;
  // Dates follow the machine's locale, as the app's do.
  const shortDay = (date: Date, options: Intl.DateTimeFormatOptions = {}) =>
    date.toLocaleDateString(undefined, { day: "numeric", month: "short", ...options });

  it("reads compactly relative to now", () => {
    expect(at(new Date(2026, 9, 6, 14, 29, 30))).toBe("now");
    // A time from a clock ahead of this one is not in the future.
    expect(at(new Date(2026, 9, 6, 14, 35))).toBe("now");
    expect(at(new Date(2026, 9, 6, 14, 25))).toBe("5m");
    expect(at(new Date(2026, 9, 6, 12, 10))).toBe("2h");
    expect(at(new Date(2026, 9, 6, 0, 5))).toBe("14h");
    expect(at(new Date(2026, 9, 5, 23, 50))).toBe("Yesterday");
    expect(at(new Date(2026, 9, 3, 9, 0))).toBe(shortDay(new Date(2026, 9, 3)));
    expect(at(new Date(2025, 11, 31, 9, 0))).toBe(shortDay(new Date(2025, 11, 31), { year: "numeric" }));
    expect(at(new Date(2025, 11, 31, 9, 0))).toMatch(/2025/);
  });

  it("gives the full date and time for the tooltip, and nothing for a missing time", () => {
    const time = activityTime(new Date(2026, 9, 3, 9, 0).toISOString(), now);
    expect(time?.full).toMatch(/2026/);
    expect(activityTime(null, now)).toBeNull();
    expect(activityTime("not a time", now)).toBeNull();
  });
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
          lines: { first: 1, last: 1 },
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

describe("who a message is from", () => {
  const me = { id: "self", label: "", is_self: true };
  const anna = { id: "p-anna", label: "Anna", is_self: false };
  const codex = (person: typeof me) => authorLabel({ Provider: { provider: "codex", model: "gpt" } }, person);

  it("calls the own message You and another person's message by their name", () => {
    expect(authorLabel("LocalHuman", me)).toBe("You");
    expect(authorLabel("LocalHuman", anna)).toBe("Anna");
  });

  it("names the own agent by itself and another person's agent with its owner", () => {
    expect(codex(me)).toBe("Codex");
    expect(codex(anna)).toBe("Codex · Anna's agent");
    expect(authorLabel({ Provider: { provider: "claude", model: "sonnet" } }, me)).toBe("Claude Code");
    expect(authorLabel({ Provider: { provider: "claude", model: "sonnet" } }, anna)).toBe(
      "Claude Code · Anna's agent",
    );
  });

  it("shows another person's message in a preview with their name and the own message as written", () => {
    expect(previewLine({ author: "LocalHuman", person: me, text: "Thanks" })).toBe("Thanks");
    expect(previewLine({ author: "LocalHuman", person: anna, text: "Thanks" })).toBe("Anna: Thanks");
    expect(
      previewLine({ author: { Provider: { provider: "codex", model: "gpt" } }, person: anna, text: "Done" }),
    ).toBe("Codex · Anna's agent: Done");
  });
});
