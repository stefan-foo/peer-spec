// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { besidePosition } from "./anchoredOverlay";
import { MenuButton } from "./MenuButton";
import { click, mount, pressKey } from "./mountForTest";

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
