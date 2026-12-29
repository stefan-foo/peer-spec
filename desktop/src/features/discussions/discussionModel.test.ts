import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionAttachment, DiscussionSummary } from "../../generated/bindings";
import {
  activityTime,
  attachmentOf,
  attentionBadge,
  authorLabel,
  linesLabel,
  previewLine,
  rowLocation,
  rowPlace,
  rowStatus,
  transcriptParticipants,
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
  visibility: "Everyone",
  may_delete: true,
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
  starter: null,
  attention: null,
  group: "Recent",
  design_request: null,
  side_chat_parent: null,
  is_fork: false,
  ...overrides,
});

describe("row details", () => {
  it("names only the agent in the preview of its message", () => {
    const fromAgent = {
      author: { Provider: { provider: "codex", model: "m" } },
      person: { id: "self", label: "", is_self: true, pin: null },
      second_agent: false,
      text: "Done",
    } as const;
    expect(previewLine(fromAgent)).toBe("Agent: Done");
    expect(previewLine({ ...fromAgent, second_agent: true })).toBe("Second agent: Done");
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
  });

  it("places a row: the whole specification, or the file of its passage once the anchor is read", () => {
    expect(rowPlace("Global", undefined)).toBe("Whole spec");
    expect(rowPlace("Inline", anchorWith(attachedAt(0, 1)))).toBe("design.md");
    expect(rowPlace("Inline", anchorWith({ Located: { Unattached: "RemovedContent" } }))).toBe("design.md");
    expect(rowPlace("Inline", undefined)).toBeNull();
  });

  it("words each attention state with a short label", () => {
    expect(attentionBadge("Question").label).toBe("Question");
    expect(attentionBadge("Review").label).toBe("Review");
    expect(attentionBadge("AgentRequest")).toMatchObject({
      icon: "agent",
      label: "Agent request",
      tone: "accent",
    });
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
    ).toBe("Archived · Unread · Attached");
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

describe("who a message is from", () => {
  const me = { id: "self", label: "", is_self: true, pin: null as string | null };
  const anna = { id: "p-anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
  const codex = (person: typeof me) => authorLabel({ Provider: { provider: "codex", model: "gpt" } }, person);

  it("calls the own message You and another person's message by their name", () => {
    expect(authorLabel("LocalHuman", me)).toBe("You");
    expect(authorLabel("LocalHuman", anna)).toBe("Anna");
  });

  it("names the own agent Agent and another person's agent with its owner, never the provider", () => {
    expect(codex(me)).toBe("Agent");
    expect(codex(anna)).toBe("Anna's agent");
    expect(authorLabel({ Provider: { provider: "claude", model: "sonnet" } }, me)).toBe("Agent");
    expect(authorLabel({ Provider: { provider: "claude", model: "sonnet" } }, anna)).toBe("Anna's agent");
  });

  it("shows another person's message in a preview with their name and the own message as written", () => {
    expect(previewLine({ author: "LocalHuman", person: me, second_agent: false, text: "Thanks" })).toBe(
      "Thanks",
    );
    expect(previewLine({ author: "LocalHuman", person: anna, second_agent: false, text: "Thanks" })).toBe(
      "Anna: Thanks",
    );
    expect(
      previewLine({
        author: { Provider: { provider: "codex", model: "gpt" } },
        person: anna,
        second_agent: false,
        text: "Done",
      }),
    ).toBe("Anna's agent: Done");
  });
});

describe("transcriptParticipants", () => {
  it("lists each person once in order of first appearance, counting a person and their agent together", () => {
    const me = { id: "self", label: "", is_self: true, pin: null };
    const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "pin-p-jana" };
    expect(
      transcriptParticipants([{ person: jana }, { person: me }, { person: jana }, { person: me }]).map(
        (person) => person.id,
      ),
    ).toEqual(["p-jana", "self"]);
  });
});
