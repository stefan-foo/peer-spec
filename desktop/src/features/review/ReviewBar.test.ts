// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, query } from "../../components/mountForTest";
import { ReviewBar } from "./ReviewBar";

describe("reader review controls", () => {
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
});
