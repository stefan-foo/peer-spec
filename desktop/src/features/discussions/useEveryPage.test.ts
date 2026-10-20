// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { DiscussionList } from "./useDiscussionList";
import { useEveryPage } from "./useEveryPage";

function list(overrides: Partial<DiscussionList> = {}): DiscussionList {
  return { items: [], hasMore: false, loading: false, failure: null, loadMore: vi.fn(), ...overrides };
}

function Probe({ open, active, scope = "spec" }: { open: DiscussionList; active: boolean; scope?: string }) {
  const shown = useEveryPage(list(), open, null, active, scope);
  return h("span", { id: "shown" }, String(shown));
}

const shownOf = (container: HTMLElement) => container.querySelector("#shown")?.textContent;

describe("useEveryPage", () => {
  it("asks for the next page only in document order, and waits while a page loads", () => {
    const loadMore = vi.fn();
    const view = mount(h(Probe, { open: list({ hasMore: true, loadMore }), active: false }));
    expect(loadMore).not.toHaveBeenCalled();
    expect(shownOf(view.container)).toBe("true");

    view.rerender(h(Probe, { open: list({ hasMore: true, loadMore }), active: true }));
    expect(loadMore).toHaveBeenCalledTimes(1);
    expect(shownOf(view.container)).toBe("false");

    view.rerender(h(Probe, { open: list({ hasMore: true, loading: true, loadMore }), active: true }));
    expect(loadMore).toHaveBeenCalledTimes(1);

    view.rerender(h(Probe, { open: list({ hasMore: false, loadMore }), active: true }));
    expect(loadMore).toHaveBeenCalledTimes(1);
    expect(shownOf(view.container)).toBe("true");
    view.unmount();
  });

  it("stops on a failed page and shows what is loaded", () => {
    const loadMore = vi.fn();
    const view = mount(
      h(Probe, { open: list({ hasMore: true, failure: "Offline", loadMore }), active: true }),
    );
    view.rerender(h(Probe, { open: list({ hasMore: true, failure: "Offline", loadMore }), active: true }));
    expect(loadMore).not.toHaveBeenCalled();
    expect(shownOf(view.container)).toBe("true");
    view.unmount();
  });

  it("stops when the order changes back", () => {
    const loadMore = vi.fn();
    const view = mount(h(Probe, { open: list({ hasMore: true, loading: true, loadMore }), active: true }));
    view.rerender(h(Probe, { open: list({ hasMore: true, loadMore }), active: false }));
    expect(loadMore).not.toHaveBeenCalled();
    view.unmount();
  });

  it("keeps the rows shown while a later reload finds one more page", () => {
    const loadMore = vi.fn();
    const view = mount(h(Probe, { open: list({ loadMore }), active: true }));
    expect(shownOf(view.container)).toBe("true");

    view.rerender(h(Probe, { open: list({ hasMore: true, loadMore }), active: true }));
    expect(loadMore).toHaveBeenCalledTimes(1);
    expect(shownOf(view.container)).toBe("true");

    // Another specification is complete only once its own pages are in.
    view.rerender(h(Probe, { open: list({ hasMore: true, loadMore }), active: true, scope: "other" }));
    expect(shownOf(view.container)).toBe("false");
    view.unmount();
  });
});
