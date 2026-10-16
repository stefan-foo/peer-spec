// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { ThreadBar } from "./ThreadBar";

const panel = () => ({
  expanded: false,
  floating: false,
  pinned: true,
  pinDisabled: false,
  onBack: vi.fn(),
  onExpandedChange: vi.fn(),
  onPinnedChange: vi.fn(),
  onClose: vi.fn(),
});

describe("discussion header navigation", () => {
  it("keeps expansion separate from the clickable attached passage", () => {
    const placement = panel();
    const view = mount(h(ThreadBar, { panel: placement, title: "Question" }));
    expect(view.container.querySelector('[aria-label="Show in document"]')).toBeNull();
    click(query(view.container, '[aria-label="Expand discussion"]'));
    expect(placement.onExpandedChange).toHaveBeenCalledWith(true);
    view.unmount();
  });

  it("puts the panel controls after the actions and menu, and pins from the thread", () => {
    const placement = panel();
    const view = mount(
      h(ThreadBar, {
        panel: { ...placement, floating: true },
        title: "Question",
        actions: h("button", { "aria-label": "Resolve" }),
        menu: h("button", { "aria-label": "Discussion actions" }),
      }),
    );
    const order = [...view.container.querySelectorAll("header button")].map((button) =>
      button.getAttribute("aria-label"),
    );
    expect(order).toEqual([
      "Back to list",
      "Resolve",
      "Discussion actions",
      "Unpin panel",
      "Expand discussion",
      "Close panel",
    ]);
    click(query(view.container, '[aria-label="Unpin panel"]'));
    expect(placement.onPinnedChange).toHaveBeenCalledWith(false);
    view.unmount();
  });

  it("names Collapse and drops Back while the list is beside the thread", () => {
    const placement = { ...panel(), expanded: true };
    const view = mount(h(ThreadBar, { panel: placement, title: "Question" }));
    expect(view.container.querySelector('[aria-label="Back to list"]')).toBeNull();
    click(query(view.container, '[aria-label="Collapse discussion"]'));
    expect(placement.onExpandedChange).toHaveBeenCalledWith(false);
    view.unmount();
  });
});
