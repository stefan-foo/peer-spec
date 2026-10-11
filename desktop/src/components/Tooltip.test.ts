// @vitest-environment happy-dom
import { createElement as h } from "react";
import { act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { IconButton } from "./Button";
import { mount, pressKey, query } from "./mountForTest";
import { tooltipHoverDelayMilliseconds } from "./Tooltip";

function tooltips(): NodeListOf<Element> {
  return document.body.querySelectorAll("[role=tooltip]");
}

function pointer(target: Element, type: string): void {
  act(() => {
    target.dispatchEvent(new Event(type, { bubbles: false }));
  });
}

describe("tooltip of an icon button", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  function mountButton(shortcut?: string) {
    const props = shortcut === undefined ? {} : { shortcut };
    return mount(h(IconButton, { label: "Hide sidebar", icon: h("span", null, "x"), ...props }));
  }

  it("appears after the pointer rests for the delay, names the button and goes when the pointer leaves", () => {
    const view = mountButton("Ctrl+B");
    const button = query(view.container, "button");
    pointer(button, "pointerenter");
    act(() => {
      vi.advanceTimersByTime(tooltipHoverDelayMilliseconds - 1);
    });
    expect(tooltips()).toHaveLength(0);
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(tooltips()).toHaveLength(1);
    expect(tooltips()[0]?.textContent).toBe("Hide sidebarCtrl+B");
    expect(button.getAttribute("aria-describedby")).toBe(tooltips()[0]?.id);
    pointer(button, "pointerleave");
    expect(tooltips()).toHaveLength(0);
    expect(button.hasAttribute("aria-describedby")).toBe(false);
    view.unmount();
  });

  it("does not appear when the pointer presses the button before the delay ends", () => {
    const view = mountButton();
    const button = query(view.container, "button");
    pointer(button, "pointerenter");
    pointer(button, "pointerdown");
    act(() => {
      vi.advanceTimersByTime(tooltipHoverDelayMilliseconds * 2);
    });
    expect(tooltips()).toHaveLength(0);
    view.unmount();
  });

  it("is dismissed by Escape, which is then not passed on", () => {
    const view = mountButton();
    const button = query(view.container, "button");
    pointer(button, "pointerenter");
    act(() => {
      vi.advanceTimersByTime(tooltipHoverDelayMilliseconds);
    });
    expect(tooltips()).toHaveLength(1);
    const reachedDocument = vi.fn();
    document.addEventListener("keydown", reachedDocument);
    const event = pressKey(button, "Escape");
    document.removeEventListener("keydown", reachedDocument);
    expect(tooltips()).toHaveLength(0);
    expect(event.defaultPrevented).toBe(true);
    expect(reachedDocument).not.toHaveBeenCalled();
    view.unmount();
  });
});
