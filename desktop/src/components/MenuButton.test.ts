// @vitest-environment happy-dom
import { createElement as h, useState } from "react";
import { act } from "react";
import { describe, expect, it, vi } from "vitest";

import { besidePosition } from "./anchoredOverlay";
import { MenuButton } from "./MenuButton";
import { click, mount, pressKey } from "./mountForTest";
import { SegmentedControl } from "./SegmentedControl";

function menus(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>(".ps-menu")];
}

function focused(): string {
  return document.activeElement?.textContent ?? "";
}

function mountMenu(onSelect: () => void, onOpenChange: (open: boolean) => void) {
  return mount(
    h(MenuButton, {
      label: "Project actions",
      icon: h("span", null, "…"),
      open: true,
      onOpenChange,
      actions: [
        {
          label: "Sort projects",
          submenu: [
            { label: "Last update time", checked: true, onSelect: () => undefined },
            { label: "Manual order", checked: false, onSelect },
          ],
        },
        { label: "Archive…", separated: true, onSelect: () => undefined },
      ],
    }),
  );
}

describe("MenuButton top-layer placement", () => {
  it("shows panels before measurement and keeps an edge-anchored menu within the window", () => {
    const show = vi.spyOn(HTMLElement.prototype, "showPopover");
    const bounds = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
      this: HTMLElement,
    ) {
      if (this.classList.contains("ps-menu")) {
        expect(show).toHaveBeenCalled();
        return new DOMRect(0, 0, 280, 200);
      }
      return new DOMRect(window.innerWidth - 30, window.innerHeight - 40, 20, 20);
    });
    try {
      const view = mountMenu(vi.fn(), vi.fn());
      const [menu] = menus(view.container);
      expect(menu?.getAttribute("popover")).toBe("manual");
      expect(menu?.style.left).toBe(`${String(window.innerWidth - 290)}px`);
      expect(menu?.style.top).toBe(`${String(window.innerHeight - 244)}px`);
      expect(menu?.dataset["placement"]).toBe("top");
      pressKey(document.activeElement as Element, "ArrowRight");
      expect(show).toHaveBeenCalledTimes(2);
      expect(menus(view.container)[1]?.getAttribute("popover")).toBe("manual");
      view.unmount();
    } finally {
      bounds.mockRestore();
      show.mockRestore();
    }
  });
});

describe("MenuButton submenus", () => {
  it("opens with Right arrow, moves within and closes back to its entry with Left arrow", () => {
    const view = mountMenu(vi.fn(), vi.fn());
    expect(focused()).toContain("Sort projects");
    expect(menus(view.container)).toHaveLength(1);

    pressKey(document.activeElement as Element, "ArrowRight");
    expect(menus(view.container)).toHaveLength(2);
    expect(focused()).toContain("Last update time");
    pressKey(document.activeElement as Element, "ArrowDown");
    expect(focused()).toContain("Manual order");

    pressKey(document.activeElement as Element, "ArrowLeft");
    expect(menus(view.container)).toHaveLength(1);
    expect(focused()).toContain("Sort projects");
    view.unmount();
  });

  it("closes only the submenu with Escape, then the menu", () => {
    const onOpenChange = vi.fn();
    const view = mountMenu(vi.fn(), onOpenChange);
    pressKey(document.activeElement as Element, "ArrowRight");
    pressKey(document.activeElement as Element, "Escape");
    expect(menus(view.container)).toHaveLength(1);
    expect(onOpenChange).not.toHaveBeenCalled();

    pressKey(document.activeElement as Element, "Escape");
    expect(onOpenChange).toHaveBeenCalledWith(false);
    view.unmount();
  });

  it("chooses a submenu entry and closes the whole menu", () => {
    const onSelect = vi.fn();
    const onOpenChange = vi.fn();
    const view = mountMenu(onSelect, onOpenChange);
    pressKey(document.activeElement as Element, "ArrowRight");
    const [, submenu] = menus(view.container);
    const manual = [...(submenu?.querySelectorAll("button") ?? [])].find((button) =>
      button.textContent.includes("Manual order"),
    );
    click(manual as HTMLElement);
    expect(onSelect).toHaveBeenCalledOnce();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    view.unmount();
  });
});

function entry(container: HTMLElement, label: string): HTMLButtonElement {
  const found = [...container.querySelectorAll<HTMLButtonElement>(".ps-menu-item")].find(
    (button) => button.querySelector(".ps-menu-label")?.textContent === label,
  );
  if (found === undefined) throw new Error(`No entry ${label}`);
  return found;
}

/** Moves the pointer onto an entry the way the browser does (React derives pointerenter from pointerover). */
function hover(target: HTMLElement): void {
  act(() => {
    target.dispatchEvent(new MouseEvent("pointerover", { bubbles: true }));
  });
}

function highlighted(container: HTMLElement): string[] {
  return [...container.querySelectorAll<HTMLButtonElement>(".ps-menu-item")]
    .filter((button) => button.hasAttribute("data-open") || button === document.activeElement)
    .map((button) => button.querySelector(".ps-menu-label")?.textContent ?? "");
}

describe("MenuButton hover between submenu entries", () => {
  function mountSorts() {
    return mount(
      h(MenuButton, {
        label: "Project actions",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange: vi.fn(),
        actions: [
          { label: "Sort projects", submenu: [{ label: "By project", onSelect: () => undefined }] },
          { label: "Sort specifications", submenu: [{ label: "By title", onSelect: () => undefined }] },
        ],
      }),
    );
  }

  it("highlights only the hovered entry and switches the submenu cleanly", () => {
    vi.useFakeTimers();
    try {
      const view = mountSorts();
      hover(entry(view.container, "Sort projects"));
      act(() => {
        vi.advanceTimersByTime(300);
      });
      expect(menus(view.container)).toHaveLength(2);
      expect(highlighted(view.container)).toEqual(["Sort projects"]);

      // The pointer moves down: the open entry gives up its highlight at once, before the switch.
      hover(entry(view.container, "Sort specifications"));
      expect(highlighted(view.container)).toEqual(["Sort specifications"]);
      expect(menus(view.container)).toHaveLength(2);

      act(() => {
        vi.advanceTimersByTime(300);
      });
      const [, submenu] = menus(view.container);
      expect(submenu?.textContent).toContain("By title");
      expect(submenu?.textContent).not.toContain("By project");
      expect(highlighted(view.container)).toEqual(["Sort specifications"]);
      view.unmount();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("MenuButton entries that keep the menu open", () => {
  it("stays open after a keepOpen entry, shows a detail, and closes after any other entry", () => {
    const onOpenChange = vi.fn();
    const onStep = vi.fn();
    const onDone = vi.fn();
    const view = mount(
      h(MenuButton, {
        label: "View",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange,
        actions: [
          { label: "Zoom", detail: "120%", disabled: true, onSelect: () => undefined },
          { label: "Zoom in", keepOpen: true, onSelect: onStep },
          { label: "Open in editor", onSelect: onDone },
        ],
      }),
    );
    const entries = [...view.container.querySelectorAll<HTMLButtonElement>(".ps-menu-item")];
    expect(entries[0]?.textContent).toContain("120%");
    expect(focused()).toContain("Zoom in");
    click(entries[1] as HTMLElement);
    expect(onStep).toHaveBeenCalledOnce();
    expect(onOpenChange).not.toHaveBeenCalled();
    click(entries[2] as HTMLElement);
    expect(onDone).toHaveBeenCalledOnce();
    expect(onOpenChange).toHaveBeenCalledWith(false);
    view.unmount();
  });
});

describe("MenuButton content entries", () => {
  it("exposes an independent switch as a checked menu checkbox", () => {
    const onSelect = vi.fn();
    const view = mount(
      h(MenuButton, {
        label: "Discussion actions",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange: vi.fn(),
        actions: [
          { label: "Auto-accept edits", checked: true, checkKind: "checkbox", keepOpen: true, onSelect },
        ],
      }),
    );
    const checkbox = view.container.querySelector('[role="menuitemcheckbox"]') as HTMLButtonElement;
    expect(checkbox.getAttribute("aria-checked")).toBe("true");
    click(checkbox);
    expect(onSelect).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("opens on an inline control when it is the only choice, preserving horizontal keys and Escape", () => {
    const onOpenChange = vi.fn();
    function ModelMenu() {
      const [value, setValue] = useState("low");
      return h(MenuButton, {
        label: "Model",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange,
        actions: [
          { kind: "header", label: "Reasoning" },
          {
            kind: "control",
            label: "Reasoning",
            content: h(SegmentedControl, {
              label: "Reasoning",
              value,
              onChange: setValue,
              segments: [
                { value: "low", label: "Low" },
                { value: "high", label: "High" },
              ],
            }),
          },
        ],
      });
    }
    const view = mount(h(ModelMenu));
    expect(focused()).toBe("Low");
    pressKey(document.activeElement as HTMLElement, "ArrowRight");
    expect(focused()).toBe("High");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(focused()).toBe("High");
    pressKey(document.activeElement as HTMLElement, "ArrowLeft");
    expect(focused()).toBe("Low");
    pressKey(document.activeElement as HTMLElement, "Escape");
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Model");
    view.unmount();
  });

  it("skips headers and reaches an inline control's tab stop with the arrow keys", () => {
    const view = mount(
      h(MenuButton, {
        label: "Model",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange: vi.fn(),
        actions: [
          { kind: "header", label: "Model" },
          { label: "Astra", checked: true, onSelect: () => undefined },
          { kind: "header", label: "Reasoning", separated: true },
          {
            kind: "control",
            label: "Reasoning",
            content: h("button", { type: "button", tabIndex: 0, className: "level" }, "Low"),
          },
        ],
      }),
    );
    expect(view.container.querySelectorAll(".ps-menu-header")).toHaveLength(2);
    expect(focused()).toBe("Astra");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(document.activeElement?.className).toBe("level");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(focused()).toBe("Astra");
    view.unmount();
  });
});

describe("MenuButton groups", () => {
  it("names each group by its heading, keeps the heading out of the keys and reserves the mark of unchecked choices", () => {
    const view = mount(
      h(MenuButton, {
        label: "Model",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange: vi.fn(),
        actions: [
          {
            kind: "group",
            label: "Codex",
            items: [
              { label: "Astra", checked: true, onSelect: () => undefined },
              { label: "Borealis", checked: false, onSelect: () => undefined },
            ],
          },
          {
            kind: "group",
            label: "Claude Code",
            separated: true,
            items: [{ label: "Sonata", checked: false, onSelect: () => undefined }],
          },
        ],
      }),
    );
    const groups = [...view.container.querySelectorAll<HTMLElement>('[role="group"]')];
    const names = groups.map(
      (group) => document.getElementById(group.getAttribute("aria-labelledby") ?? "")?.textContent,
    );
    expect(names).toEqual(["Codex", "Claude Code"]);
    expect(groups[1]?.querySelector('[role="menuitemradio"]')?.textContent).toBe("Sonata");
    // Every choice keeps the room of the check; only the checked one shows it.
    expect(view.container.querySelectorAll(".ps-menu-check")).toHaveLength(3);
    expect(view.container.querySelectorAll(".ps-menu-check[data-checked]")).toHaveLength(1);
    expect(focused()).toBe("Astra");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(focused()).toBe("Borealis");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(focused()).toBe("Sonata");
    pressKey(document.activeElement as HTMLElement, "ArrowDown");
    expect(focused()).toBe("Astra");
    view.unmount();
  });
});

describe("besidePosition", () => {
  const viewport = { width: 800, height: 600 };
  const size = { width: 200, height: 100 };

  it("opens at the trailing edge, level with the anchor and its menu padding", () => {
    const place = besidePosition({ top: 100, left: 20, right: 220 }, size, viewport, 2, 5);
    expect(place).toEqual({ placement: "right", left: 222, top: 95 });
  });

  it("flips to the leading edge at the window edge", () => {
    const place = besidePosition({ top: 100, left: 580, right: 780 }, size, viewport, 2, 5);
    expect(place).toEqual({ placement: "left", left: 378, top: 95 });
  });

  it("keeps a tall submenu inside the window", () => {
    const place = besidePosition(
      { top: 560, left: 20, right: 220 },
      { width: 200, height: 300 },
      viewport,
      2,
      5,
    );
    expect(place.top).toBe(292);
  });
});

describe("MenuButton keyboard", () => {
  it("keeps Escape local when every menu action is disabled", () => {
    const onOpenChange = vi.fn();
    const view = mount(
      h(MenuButton, {
        label: "Busy actions",
        icon: h("span", null, "…"),
        open: true,
        onOpenChange,
        actions: [{ label: "Save", disabled: true, onSelect: vi.fn() }],
      }),
    );
    expect(document.activeElement?.getAttribute("role")).toBe("menu");
    pressKey(document.activeElement as HTMLElement, "Escape");
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Busy actions");
    view.unmount();
  });

  it("keeps activation keys from the row around it but passes application shortcuts and Escape on", () => {
    const view = mount(
      h(MenuButton, {
        label: "Project actions",
        icon: h("span", null, "…"),
        open: false,
        onOpenChange: vi.fn(),
        actions: [{ label: "Archive…", onSelect: () => undefined }],
      }),
    );
    const button = view.container.querySelector("button") as HTMLButtonElement;
    const reachedWindow = vi.fn();
    window.addEventListener("keydown", reachedWindow);
    pressKey(button, "Enter");
    expect(reachedWindow).not.toHaveBeenCalled();
    pressKey(button, "b", { ctrlKey: true });
    expect(reachedWindow).toHaveBeenCalledTimes(1);
    pressKey(button, "Escape");
    expect(reachedWindow).toHaveBeenCalledTimes(2);
    window.removeEventListener("keydown", reachedWindow);
    view.unmount();
  });
});
