// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { mount, query } from "../components/mountForTest";
import { RegionMoveButton } from "./RegionMoveButton";

it("lets the new layout measure the region at the drop before clearing the drag", () => {
  const releases: { side: string; left: number }[] = [];
  const view = mount(
    h("div", { className: "shell" },
      h("aside", { id: "shell-panel" }, h(RegionMoveButton, {
        region: "panel",
        side: "right",
        onMove: (side) => {
          const panel = query(view.container, "#shell-panel");
          releases.push({ side, left: panel.getBoundingClientRect().left });
        },
      })),
    ),
  );
  try {
    const body = query(view.container, ".shell");
    const panel = query(body, "#shell-panel");
    const button = query(panel, "button");
    vi.spyOn(body, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 1000, 600));
    vi.spyOn(panel, "getBoundingClientRect").mockImplementation(
      () => new DOMRect(640 + (parseFloat(panel.style.translate) || 0), 0, 360, 600),
    );
    Object.defineProperty(button, "setPointerCapture", { value: vi.fn() });
    const pointer = (type: string, clientX: number) => {
      act(() => {
        button.dispatchEvent(new PointerEvent(type, { button: 0, bubbles: true, clientX, pointerId: 1 }));
      });
    };

    pointer("pointerdown", 950);
    pointer("pointerup", 950);
    expect(releases).toEqual([]);

    pointer("pointerdown", 950);
    pointer("pointermove", 450);
    pointer("pointerup", 450);
    expect(releases).toEqual([]);

    pointer("pointerdown", 950);
    pointer("pointermove", 100);
    expect(body.getAttribute("data-dock-target")).toBe("left");
    expect(panel.getBoundingClientRect().left).toBe(0);
    pointer("pointerup", 100);

    expect(releases).toEqual([{ side: "left", left: 0 }]);
    expect(panel.style.translate).toBe("");
    expect(body.hasAttribute("data-moving-region")).toBe(false);
  } finally {
    view.unmount();
  }
});
