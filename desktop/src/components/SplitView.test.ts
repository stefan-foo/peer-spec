// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { fire, mount, pressKey, query } from "./mountForTest";
import { type SplitPaneSpec, SplitView } from "./SplitView";

const panes: SplitPaneSpec[] = [
  {
    id: "sidebar",
    label: "Projects sidebar",
    defaultSize: 310,
    minSize: 250,
    maxSize: 440,
    content: "Sidebar",
  },
  { id: "reader", label: "Reader", minSize: 360, content: "Reader" },
  { id: "inspector", label: "Inspector", defaultSize: 420, minSize: 340, maxSize: 600, content: "Inspector" },
];

describe("SplitView", () => {
  it("renders the panes with ARIA separators that report the controlled pane's size", () => {
    const view = mount(h(SplitView, { orientation: "horizontal", panes }));
    const separators = [...view.container.querySelectorAll("[role=separator]")];
    expect(separators).toHaveLength(2);
    expect(separators.map((separator) => separator.getAttribute("aria-label"))).toEqual([
      "Resize projects sidebar",
      "Resize inspector",
    ]);
    expect(separators.map((separator) => separator.getAttribute("aria-valuenow"))).toEqual(["310", "420"]);
    expect(separators[0]?.getAttribute("aria-orientation")).toBe("vertical");
    expect(separators[0]?.getAttribute("aria-valuemin")).toBe("250");
    expect(separators[0]?.getAttribute("aria-valuemax")).toBe("440");
    view.unmount();
  });

  it("resizes the sidebar with the arrow keys and reports it", () => {
    const onResize = vi.fn();
    const view = mount(h(SplitView, { orientation: "horizontal", panes, onResize }));
    const divider = query(view.container, "[role=separator]");
    pressKey(divider, "ArrowRight");
    expect(divider.getAttribute("aria-valuenow")).toBe("320");
    expect(onResize).toHaveBeenLastCalledWith("sidebar", 320);
    pressKey(divider, "ArrowLeft", { shiftKey: true });
    expect(divider.getAttribute("aria-valuenow")).toBe("270");
    view.unmount();
  });

  it("grows a trailing pane when its divider moves toward the start", () => {
    const view = mount(h(SplitView, { orientation: "horizontal", panes }));
    const divider = view.container.querySelectorAll("[role=separator]")[1];
    if (divider === undefined) throw new Error("missing divider");
    pressKey(divider, "ArrowLeft");
    expect(divider.getAttribute("aria-valuenow")).toBe("430");
    view.unmount();
  });

  it("keeps sizes within the limits, jumps to them and restores the default", () => {
    const view = mount(h(SplitView, { orientation: "horizontal", panes }));
    const divider = query(view.container, "[role=separator]");
    pressKey(divider, "End");
    expect(divider.getAttribute("aria-valuenow")).toBe("440");
    pressKey(divider, "ArrowRight");
    expect(divider.getAttribute("aria-valuenow")).toBe("440");
    pressKey(divider, "Home");
    expect(divider.getAttribute("aria-valuenow")).toBe("250");
    pressKey(divider, "Enter");
    expect(divider.getAttribute("aria-valuenow")).toBe("310");
    view.unmount();
  });

  it("restores the default size on double click", () => {
    const view = mount(h(SplitView, { orientation: "horizontal", panes }));
    const divider = query(view.container, "[role=separator]");
    pressKey(divider, "End");
    fire(divider, "dblclick");
    expect(divider.getAttribute("aria-valuenow")).toBe("310");
    view.unmount();
  });

  it("leaves unrelated keys alone", () => {
    const view = mount(h(SplitView, { orientation: "horizontal", panes }));
    expect(pressKey(query(view.container, "[role=separator]"), "a").defaultPrevented).toBe(false);
    view.unmount();
  });

  it("hides a collapsed pane and its divider, and keeps its size for when it returns", () => {
    const sized = (collapsed: boolean): SplitPaneSpec[] =>
      panes.map((pane) => (pane.id === "sidebar" ? { ...pane, collapsed } : pane));
    const view = mount(h(SplitView, { orientation: "horizontal", panes: sized(false) }));
    pressKey(query(view.container, "[role=separator]"), "ArrowRight");
    view.rerender(h(SplitView, { orientation: "horizontal", panes: sized(true) }));
    expect(query(view.container, "#ps-split-pane-sidebar").hidden).toBe(true);
    expect(view.container.querySelectorAll("[role=separator]")).toHaveLength(1);
    view.rerender(h(SplitView, { orientation: "horizontal", panes: sized(false) }));
    expect(query(view.container, "#ps-split-pane-sidebar").hidden).toBe(false);
    expect(query(view.container, "[role=separator]").getAttribute("aria-valuenow")).toBe("320");
    view.unmount();
  });

  it("refuses a split without exactly one flexible pane", () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
    expect(() => mount(h(SplitView, { orientation: "horizontal", panes: panes.slice(0, 1) }))).toThrow(
      /exactly one/,
    );
    error.mockRestore();
  });
});
