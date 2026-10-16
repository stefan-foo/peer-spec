// @vitest-environment happy-dom
import { createElement as h } from "react";
import { assert, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { ReviewBar } from "./ReviewBar";
import { InlineSuggestionActions } from "./InlineSuggestionActions";
import { orderedPassages } from "./inlineReviewModel";
import { reviewDocuments, reviewPresentation } from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { EntityCache } from "../../app/entityCache";

describe("reader review controls", () => {
  it("names the specification-wide bulk scope and unplaced review, and announces a decision politely", () => {
    const onDecide = vi.fn();
    const onDecideFocused = vi.fn();
    const onExactSource = vi.fn();
    const onDone = vi.fn();
    const suggestion = {
      presentation: reviewPresentation(),
      review: new ReviewStore(new EntityCache()).of("c1"),
    };
    const props = {
      counts: [
        { path: "requirements.md", count: 4 },
        { path: "design.md", count: 2 },
      ],
      outstanding: 2,
      unplaced: [suggestion],
      busy: false,
      source: false,
      canShowRead: true,
      file: "requirements.md",
      wholeFile: null,
      position: { index: 2, total: 6 },
      canPrevious: false,
      canNext: true,
      onPrevious: vi.fn(),
      onNext: vi.fn(),
      onShowRead: vi.fn(),
      focused: { accept: true, reject: true },
      onDecideFocused,
      onDecide,
      onExactSource,
      onDone,
      canAccept: true,
      canReject: true,
      announcement: "Change accepted.",
    };
    const view = mount(h(ReviewBar, props));
    expect(query(view.container, '[role="toolbar"]').getAttribute("aria-label")).toBe("Review suggestions");
    expect(query(view.container, ".reader-review-counts").title).toBe(
      "4 changes in requirements.md · 2 changes in design.md",
    );
    expect(view.container.textContent).toContain("6 left · requirements.md");
    expect(view.container.textContent).toContain("1 suggestion cannot be shown in place");
    expect(query(view.container, ".reader-review-position").textContent).toBe("Change 2 of 6");
    click(query(view.container, '[title="Accept the focused change (A)"]'));
    expect(onDecideFocused).toHaveBeenCalledWith("accept");
    click(query(view.container, '[aria-label="Accept all 6 changes in 2 files in this specification"]'));
    expect(onDecide).toHaveBeenCalledWith("acceptAll");
    // Reject all is the destructive entry of the ⋯ menu.
    click(query(view.container, '[aria-label="More review actions"]'));
    const rejectAll = query(document.body, '.ps-menu-item[data-destructive="true"]');
    expect(rejectAll.textContent).toBe("Reject all 2 suggestions");
    click(rejectAll);
    expect(onDecide).toHaveBeenCalledWith("reject");
    click(query(view.container, '[aria-label="Review exact source for suggestion 1"]'));
    expect(onExactSource).toHaveBeenCalledWith(suggestion);
    click(
      Array.from(view.container.querySelectorAll("button")).find(
        (button) => button.textContent.trim() === "Done",
      ) ?? view.container,
    );
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(query(view.container, '[aria-live="polite"]').textContent).toBe("Change accepted.");
    view.rerender(h(ReviewBar, { ...props, source: true }));
    expect(view.container.textContent).toContain("Show in Read");
    expect(view.container.textContent).not.toContain("Previous");
    view.unmount();
  });

  it("keeps the focus in the bar when the stepped control becomes unavailable, so review keys still reach the reader", () => {
    const props = {
      counts: [{ path: "requirements.md", count: 2 }],
      outstanding: 1,
      unplaced: [],
      busy: false,
      source: false,
      canShowRead: true,
      file: "requirements.md",
      wholeFile: null,
      position: { index: 1, total: 2 },
      canPrevious: false,
      canNext: true,
      onPrevious: vi.fn(),
      onNext: vi.fn(),
      onShowRead: vi.fn(),
      focused: { accept: true, reject: true },
      onDecideFocused: vi.fn(),
      onDecide: vi.fn(),
      onExactSource: vi.fn(),
      onDone: vi.fn(),
      canAccept: true,
      canReject: true,
      announcement: "",
    };
    const view = mount(h(ReviewBar, props));
    query(view.container, '[aria-label="Next suggested change"]').focus();
    view.rerender(h(ReviewBar, { ...props, position: { index: 2, total: 2 }, canNext: false }));
    expect(document.activeElement).toBe(query(view.container, '[role="toolbar"]'));
    view.unmount();
  });

  it("offers a block acceptance and labels whole-suggestion rejection honestly", () => {
    const presentation = reviewPresentation();
    const review = new ReviewStore(new EntityCache()).of("c1");
    const entry = orderedPassages([{ presentation, review }], reviewDocuments)[0];
    assert(entry !== undefined);
    const onDecide = vi.fn();
    const view = mount(
      h(InlineSuggestionActions, {
        entry,
        title: "Requirements",
        busy: false,
        onDecide,
        onDiscussion: vi.fn(),
      }),
    );
    click(query(view.container, '[aria-label="Accept change in Requirements, block 3"]'));
    expect(onDecide).toHaveBeenCalledWith(entry, {
      kind: "acceptBlock",
      relativePath: "requirements.md",
      blockId: "block-2",
    });
    expect(
      query(view.container, '[aria-label="Reject suggestion containing change in Requirements, block 3"]')
        .title,
    ).toContain("entire suggestion");
    view.unmount();
  });
});
