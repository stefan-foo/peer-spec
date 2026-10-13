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
  it("keeps expansion separate from the clickable attached passage", () => {
    const placement = panel();
    const view = mount(h(ThreadBar, { panel: placement, title: "Question" }));
    expect(view.container.querySelector('[aria-label="Show in document"]')).toBeNull();
    click(query(view.container, '[aria-label="Open chat"]'));
    expect(placement.onExpandedChange).toHaveBeenCalledWith(true);
    view.unmount();
  });
});
