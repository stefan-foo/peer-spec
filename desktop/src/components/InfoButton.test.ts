// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { type MockInstance, afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { InfoButton } from "./InfoButton";
import { click, fire, mount, pressKey, query } from "./mountForTest";

let showPopover: MockInstance<HTMLElement["showPopover"]>;

const details = "A single worker runs submitted requests one at a time.";

/** The explanation enters the browser top layer while retaining its interaction ancestry. */
function popover(): Element | null {
  return document.querySelector(".ps-info-popover");
}

describe("InfoButton", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    showPopover = vi.spyOn(HTMLElement.prototype, "showPopover");
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("names the topic and describes it for assistive technology without opening", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    expect(button.getAttribute("aria-label")).toBe("About editing mode");
    expect(button.getAttribute("aria-expanded")).toBe("false");
    const description = document.getElementById(button.getAttribute("aria-describedby") ?? "");
    expect(description?.textContent).toBe(details);
    expect(popover()).toBeNull();
    view.unmount();
  });

  it("opens on click, stays open, and closes on a second click", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(showPopover).toHaveBeenCalledOnce();
    expect(popover()?.textContent).toBe(details);
    expect(button.getAttribute("aria-controls")).toBe(popover()?.id);
    click(button);
    expect(popover()).toBeNull();
    view.unmount();
  });

  it("keeps help inside a modal's interaction boundary while showing it in the top layer", () => {
    const view = mount(h("dialog", { open: true }, h(InfoButton, { title: "About editing mode", details })));
    const dialog = query(view.container, "dialog");
    const button = query(dialog, "button");
    click(button);
    expect(showPopover).toHaveBeenCalledOnce();
    expect(popover()?.getAttribute("popover")).toBe("manual");
    expect(popover()?.closest("dialog")).toBe(dialog);
    expect(popover()?.textContent).toBe(details);
    pressKey(button, "Escape");
    expect(popover()).toBeNull();
    expect(dialog.hasAttribute("open")).toBe(true);
    view.unmount();
  });

  it("closes on Escape and keeps focus on the button", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    button.focus();
    click(button);
    pressKey(button, "Escape");
    expect(popover()).toBeNull();
    expect(document.activeElement).toBe(button);
    view.unmount();
  });

  it("consumes Escape when mouse activation leaves focus outside the info button", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    click(query(view.container, "button"));
    const event = pressKey(document.body, "Escape");
    expect(event.defaultPrevented).toBe(true);
    expect(popover()).toBeNull();
    view.unmount();
  });

  it("closes when the pointer is pressed outside", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    click(query(view.container, "button"));
    fire(document.body, "pointerdown");
    expect(popover()).toBeNull();
    view.unmount();
  });

  it("closes when the window loses the focus, as a click in a document frame makes it", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    click(query(view.container, "button"));
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(popover()).toBeNull();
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
    expect(popover()).not.toBeNull();
    view.unmount();
  });

  it("opens on hover and closes shortly after the pointer leaves", () => {
    const view = mount(h(InfoButton, { title: "About editing mode", details }));
    const button = query(view.container, "button");
    fire(button, "pointerover");
    expect(popover()).not.toBeNull();
    fire(button, "pointerout");
    expect(popover()).not.toBeNull();
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(popover()).toBeNull();
    view.unmount();
  });
});
