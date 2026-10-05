// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { InfoButton } from "./InfoButton";
import { click, fire, mount, pressKey, query } from "./mountForTest";

const details = "A single worker runs submitted requests one at a time.";

function popover(container: HTMLElement): Element | null {
  return container.querySelector(".ps-info-popover");
}

describe("InfoButton", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("names the topic and describes it for assistive technology without opening", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    expect(button.getAttribute("aria-label")).toBe("About editing mode");
    expect(button.getAttribute("aria-expanded")).toBe("false");
    const description = document.getElementById(button.getAttribute("aria-describedby") ?? "");
    expect(description?.textContent).toBe(details);
    expect(popover(view.container)).toBeNull();
    view.unmount();
  });

  it("opens on click, stays open, and closes on a second click", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(popover(view.container)?.textContent).toBe(details);
    expect(button.getAttribute("aria-controls")).toBe(popover(view.container)?.id);
    click(button);
    expect(popover(view.container)).toBeNull();
    view.unmount();
  });

  it("closes on Escape and keeps focus on the button", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    button.focus();
    click(button);
    pressKey(button, "Escape");
    expect(popover(view.container)).toBeNull();
    expect(document.activeElement).toBe(button);
    view.unmount();
  });

  it("closes when the pointer is pressed outside", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    click(query(view.container, "button"));
    fire(document.body, "pointerdown");
    expect(popover(view.container)).toBeNull();
    view.unmount();
  });

  it("keeps a click-opened popover when the pointer leaves", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    click(button);
    fire(button, "pointerout");
    act(() => {
      vi.advanceTimersByTime(500);
    });
    expect(popover(view.container)).not.toBeNull();
    view.unmount();
  });

  it("opens on hover and closes shortly after the pointer leaves", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    fire(button, "pointerover");
    expect(popover(view.container)).not.toBeNull();
    fire(button, "pointerout");
    expect(popover(view.container)).not.toBeNull();
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(popover(view.container)).toBeNull();
    view.unmount();
  });
});
