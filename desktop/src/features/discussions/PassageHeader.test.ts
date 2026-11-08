// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";
import { mount } from "../../components/mountForTest";
import type { DiscussionAnchor } from "../../generated/bindings";
import { PassageHeader } from "./DiscussionThread";
import { attachmentOf } from "./discussionModel";

const anchor: DiscussionAnchor = {
  original: {
    relative_path: "main.inventory.json",
    original_revision: "r1",
    range: { start: 0, end: 30 },
    kind: "Passage",
    selected_source: '{"id":"L17","room":"R1"}',
    context: { before: "", after: "" },
    original_file_identity: "file",
  },
  attachment_version: 1,
  current: {
    Located: {
      Attached: {
        relative_path: "main.inventory.json",
        revision: "r1",
        range: { start: 0, end: 30 },
        lines: { first: 1, last: 1 },
        basis: "SameRevision",
      },
    },
  },
};

describe("viewer passage header", () => {
  it("replaces source JSON with the retained human label and keeps document navigation", () => {
    const show = vi.fn();
    const view = mount(
      h(PassageHeader, {
        anchor,
        attachment: attachmentOf(anchor),
        viewerLabel: "Item · Stock shelf",
        onShowInDocument: show,
      }),
    );
    expect(view.container.textContent).toContain("Item · Stock shelf");
    expect(view.container.textContent).not.toContain('"id":"L17"');
    view.container.querySelector("button")?.click();
    expect(show).toHaveBeenCalledOnce();
    view.rerender(h(PassageHeader, { anchor, attachment: attachmentOf(anchor), onShowInDocument: show }));
    expect(view.container.textContent).toContain(anchor.original.selected_source);
    view.unmount();
  });
});
