// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { ThreadBar } from "./ThreadBar";

const panel = () => ({
  expanded: false,
  floating: false,
  onBack: vi.fn(),
  onExpandedChange: vi.fn(),
  onClose: vi.fn(),
});

describe("discussion header navigation", () => {
  it("exposes the passage jump separately from expanding the chat", () => {
    const placement = panel();
    const show = vi.fn();
    const view = mount(h(ThreadBar, { panel: placement, title: "Question", onShowInDocument: show }));
    click(query(view.container, '[aria-label="Show in document"]'));
    expect(show).toHaveBeenCalledOnce();
    expect(placement.onExpandedChange).not.toHaveBeenCalled();
    click(query(view.container, '[aria-label="Open chat"]'));
    expect(placement.onExpandedChange).toHaveBeenCalledWith(true);
    expect(show).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("keeps expansion available without offering a jump to an unavailable passage", () => {
    const view = mount(h(ThreadBar, { panel: panel(), title: "Unattached question" }));
    expect(view.container.querySelector('[aria-label="Show in document"]')).toBeNull();
    expect(query(view.container, '[aria-label="Open chat"]')).toBeDefined();
    view.unmount();
  });
});
