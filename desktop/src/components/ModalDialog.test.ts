// @vitest-environment happy-dom
import { act, createElement as h, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ModalDialog } from "./ModalDialog";
import { type Mounted, mount, pressKey, query } from "./mountForTest";

function modal(props: { title: string; onCancel: () => void; busy?: boolean }, children: ReactNode) {
  return h(ModalDialog, { ...props, children });
}

let view: Mounted;
afterEach(() => {
  view.unmount();
});

describe("modal Escape ownership", () => {
  it("requests cancellation from a focused search and suppresses the native default", () => {
    const onCancel = vi.fn();
    view = mount(modal({ title: "Git", onCancel }, h("input", { type: "search" })));
    const key = pressKey(query(view.container, "input"), "Escape");
    expect(key.defaultPrevented).toBe(true);
    // Browsers that support native Escape cancellation only dispatch it when keydown was not cancelled.
    if (!key.defaultPrevented) {
      act(() => {
        query(view.container, "dialog").dispatchEvent(new Event("cancel", { cancelable: true }));
      });
    }
    expect(onCancel).toHaveBeenCalledOnce();
    expect(query(view.container, "dialog").hasAttribute("open")).toBe(true);
  });
  it("consumes Escape while busy without abandoning the operation", () => {
    const onCancel = vi.fn();
    view = mount(modal({ title: "Working", busy: true, onCancel }, h("input")));
    expect(pressKey(query(view.container, "input"), "Escape").defaultPrevented).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
  });
  it("leaves an already handled Escape with its child control", () => {
    const onCancel = vi.fn();
    view = mount(
      modal(
        { title: "Edit", onCancel },
        h("input", {
          onKeyDown: (event) => {
            event.preventDefault();
          },
        }),
      ),
    );
    pressKey(query(view.container, "input"), "Escape");
    expect(onCancel).not.toHaveBeenCalled();
  });
  it("does not close the dialog for a menu's Escape or an unrelated key", () => {
    const onCancel = vi.fn();
    view = mount(modal({ title: "Git", onCancel }, h("div", { role: "menu" }, h("button"))));
    expect(pressKey(query(view.container, "button"), "Escape").defaultPrevented).toBe(true);
    expect(pressKey(query(view.container, "dialog"), "Enter").defaultPrevented).toBe(false);
    expect(onCancel).not.toHaveBeenCalled();
  });
  it("closes only the nested dialog that owns the key", () => {
    const outer = vi.fn();
    const inner = vi.fn();
    view = mount(
      modal({ title: "Outer", onCancel: outer }, modal({ title: "Inner", onCancel: inner }, h("input"))),
    );
    pressKey(query(view.container, "input"), "Escape");
    expect(inner).toHaveBeenCalledOnce();
    expect(outer).not.toHaveBeenCalled();
  });
  it("preserves a native cancellation request independently of keyboard handling", () => {
    const onCancel = vi.fn();
    view = mount(modal({ title: "Git", onCancel }, h("input")));
    const event = new Event("cancel", { cancelable: true });
    act(() => {
      query(view.container, "dialog").dispatchEvent(event);
    });
    expect(event.defaultPrevented).toBe(true);
    expect(onCancel).toHaveBeenCalledOnce();
  });
});
