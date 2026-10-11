// @vitest-environment happy-dom
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { type Mounted, mount, query } from "../../components/mountForTest";
import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import { PostedDiscussionRow } from "./DiscussionRow";

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Global",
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
    person: { id: "self", label: "", is_self: true },
    text: "What do we call it?",
  },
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

describe("one discussion list", () => {
  let mounted: Mounted | null = null;
  afterEach(() => {
    mounted?.unmount();
    mounted = null;
  });

  const render = (row: DiscussionSummary, rowAnchor: DiscussionAnchor | undefined): HTMLElement => {
    mounted = mount(
      createElement(PostedDiscussionRow, {
        summary: row,
        anchor: rowAnchor,
        queuePosition: undefined,
        now: new Date(),
      }),
    );
    return query(mounted.container, ".discussion-row");
  };

  it("shows an inline discussion with its kind and the place the core located it", () => {
    const row = render(summary({ scope: "Inline", title: "Lines" }), anchor);
    expect(row.dataset.scope).toBe("Inline");
    expect(query(row, ".discussion-row-status").textContent).toBe(
      "requirements.md · Lines 21–28 · What do we call it?",
    );
    expect(query(row, ".discussion-row-detail .ps-visually-hidden").textContent).toContain(
      "Inline discussion at requirements.md · Lines 21–28",
    );
  });

  it("shows a specification discussion without a location", () => {
    const row = render(summary({}), undefined);
    expect(row.dataset.scope).toBe("Global");
    expect(query(row, ".discussion-row-status").textContent).toBe("What do we call it?");
    expect(query(row, ".discussion-row-detail .ps-visually-hidden").textContent).toContain(
      "Specification discussion",
    );
  });
});
