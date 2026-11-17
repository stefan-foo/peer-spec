// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { mount, query } from "../components/mountForTest";
import { RegionMoveButton } from "./RegionMoveButton";
import type { DockRegion } from "./windowLayout";

function mountGrip(region: DockRegion) {
  const onMove = vi.fn();
  const view = mount(
    h("div", { className: "shell" }, h(RegionMoveButton, { region, side: "right", onMove })),
  );
  const shell = query(view.container, ".shell");
  const button = query(shell, "button");
  vi.spyOn(shell, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 1000, 600));
  Object.defineProperty(button, "setPointerCapture", { value: vi.fn() });
  const pointer = (type: string, clientX: number, clientY: number) => {
    act(() => {
      button.dispatchEvent(
        new PointerEvent(type, { button: 0, bubbles: true, clientX, clientY, pointerId: 1 }),
      );
    });
  };
  const press = (key: string) => {
    act(() => {
      button.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    });
  };
  return {
    onMove,
    pointer,
    press,
    preview: () => shell.querySelector(".dock-preview"),
    unmount: view.unmount,
  };
}

it("previews a side destination and only moves the panel when released there", () => {
  const { onMove, pointer, preview, unmount } = mountGrip("panel");
  try {
    pointer("pointerdown", 950, 50);
    pointer("pointerup", 950, 50);
    expect(onMove).not.toHaveBeenCalled();

    pointer("pointerdown", 950, 50);
    pointer("pointermove", 500, 500);
    expect(preview()?.querySelector('[data-edge="bottom"]')).toBeNull();
    pointer("pointerup", 500, 500);
    expect(onMove).not.toHaveBeenCalled();

    pointer("pointerdown", 950, 50);
    pointer("pointermove", 100, 50);
    expect(preview()?.getAttribute("data-dock-target")).toBe("left");
    expect(onMove).not.toHaveBeenCalled();
    pointer("pointerup", 100, 50);
    expect(onMove).toHaveBeenCalledExactlyOnceWith("left");
    expect(preview()).toBeNull();
  } finally {
    unmount();
  }
});

it("supports a vertical Git drag, including escape and release outside the workspace", () => {
  const { onMove, pointer, press, preview, unmount } = mountGrip("git");
  try {
    pointer("pointerdown", 950, 50);
    pointer("pointermove", 950, 520);
    expect(preview()?.getAttribute("data-dock-target")).toBe("bottom");
    press("Escape");
    expect(preview()).toBeNull();
    pointer("pointerup", 950, 520);
    expect(onMove).not.toHaveBeenCalled();

    pointer("pointerdown", 950, 50);
    pointer("pointermove", 950, 520);
    pointer("pointerup", 950, 610);
    expect(onMove).not.toHaveBeenCalled();

    pointer("pointerdown", 950, 50);
    pointer("pointermove", 950, 520);
    pointer("pointerup", 950, 520);
    expect(onMove).toHaveBeenCalledExactlyOnceWith("bottom");
    expect(preview()).toBeNull();
  } finally {
    unmount();
  }
});

it("offers the bottom destination on the Git grip keyboard controls", () => {
  const git = mountGrip("git");
  const projects = mountGrip("navigator");
  try {
    git.press("ArrowDown");
    projects.press("ArrowDown");
    expect(git.onMove).toHaveBeenCalledExactlyOnceWith("bottom");
    expect(projects.onMove).not.toHaveBeenCalled();
  } finally {
    git.unmount();
    projects.unmount();
  }
});
