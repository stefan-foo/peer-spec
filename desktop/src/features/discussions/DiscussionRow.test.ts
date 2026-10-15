// @vitest-environment happy-dom
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { type Mounted, mount, query } from "../../components/mountForTest";
import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import { PostedDiscussionRow } from "./DiscussionRow";
import type { RowAgentStatus } from "./rowAgentStatus";

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Global",
  visibility: "Everyone",
  may_delete: true,
  title: "Naming",
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  has_unread_agent_reply: false,
  last_activity_at: null,
  preview: {
    author: "LocalHuman",
    person: { id: "self", label: "", is_self: true, pin: null },
    text: "What do we call it?",
  },
  starter: null,
  attention: null,
  group: "Recent",
  ...overrides,
});

const anchor: DiscussionAnchor = {
  original: {
    relative_path: "requirements.md",
    original_revision: "a".repeat(64),
    range: { start: 10, end: 20 },
    kind: "Passage",
    selected_source: "the passage",
    context: { before: "", after: "" },
    original_file_identity: "file",
  },
  attachment_version: 1,
  current: {
    Located: {
      Attached: {
        relative_path: "requirements.md",
        revision: "r",
        range: { start: 300, end: 520 },
        lines: { first: 21, last: 28 },
        basis: "UniqueChangedRevision",
      },
    },
  },
};

describe("a Discussions panel row", () => {
  let mounted: Mounted | null = null;
  afterEach(() => {
    mounted?.unmount();
    mounted = null;
  });

  const render = (
    row: DiscussionSummary,
    rowAnchor: DiscussionAnchor | undefined,
    status: RowAgentStatus | null = null,
  ): HTMLElement => {
    mounted = mount(
      createElement(PostedDiscussionRow, { summary: row, anchor: rowAnchor, status, now: new Date() }),
    );
    return query(mounted.container, ".discussion-row");
  };

  it("shows an inline discussion's newest message with its file at the right", () => {
    const row = render(summary({ scope: "Inline", title: "Lines" }), anchor);
    expect(row.dataset.scope).toBe("Inline");
    expect(query(row, ".discussion-row-preview").textContent).toBe("What do we call it?");
    expect(query(row, ".discussion-row-place").textContent).toBe("requirements.md");
    expect(query(row, ".discussion-row-detail .ps-visually-hidden").textContent).toContain(
      "Inline discussion at requirements.md · Lines 21–28",
    );
  });

  it("shows the agent's status in words instead of the message, and a specification discussion's place", () => {
    const row = render(summary({ is_unread: true }), undefined, {
      text: "Waiting for your answer",
      tone: "attention",
    });
    expect(row.dataset.unread).toBe("true");
    expect(query(row, ".discussion-row-status").textContent).toBe("Waiting for your answer");
    expect(query(row, ".discussion-row-status").dataset.tone).toBe("attention");
    expect(row.querySelector(".discussion-row-preview")).toBeNull();
    expect(query(row, ".discussion-row-place").textContent).toBe("Whole spec");
  });
});
