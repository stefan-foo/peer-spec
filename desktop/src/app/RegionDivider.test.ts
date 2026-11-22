// @vitest-environment happy-dom
import { createElement as h, createRef } from "react";
import { describe, expect, it, vi } from "vitest";

import { fire, mount, pressKey, query } from "../components/mountForTest";
import { keyStep } from "../components/splitMath";
import { RegionDivider } from "./RegionDivider";
import { gitHeight, navigatorWidth, panelWidth } from "./windowLayout";

describe("resizing docked regions", () => {
  it.each(["Enter", "double-click"])("saves the default on %s even when the window limits the panel", (gesture) => {
    const onCommit = vi.fn();
    const view = mount(
      h(RegionDivider, {
        label: "Discussions panel width",
        region: "panel",
        side: "right",
        size: 312,
        limits: panelWidth,
        maximum: 312,
        property: "--resize-panel-width",
        target: createRef<HTMLElement>(),
        onCommit,
      }),
    );
    try {
      const divider = query(view.container, '[role="separator"]');
      pressKey(divider, "ArrowLeft");
      expect(onCommit).not.toHaveBeenCalled();
      if (gesture === "Enter") pressKey(divider, "Enter");
      else fire(divider, "dblclick");
      expect(onCommit).toHaveBeenCalledExactlyOnceWith(panelWidth.default);
    } finally {
      view.unmount();
    }
  });

  it.each([
    { region: "panel", side: "left", grow: "ArrowRight", shrink: "ArrowLeft", limits: panelWidth },
    { region: "navigator", side: "right", grow: "ArrowLeft", shrink: "ArrowRight", limits: navigatorWidth },
    { region: "git", side: "bottom", grow: "ArrowUp", shrink: "ArrowDown", limits: gitHeight },
  ] as const)(
    "grows the $region on the $side toward the document",
    ({ region, side, grow, shrink, limits }) => {
      const onCommit = vi.fn();
      const view = mount(
        h(RegionDivider, {
          label: "Region size",
          region,
          side,
          size: limits.default,
          limits,
          maximum: limits.maximum,
          property: "--region-width",
          target: createRef<HTMLElement>(),
          onCommit,
        }),
      );
      try {
        const separator = query(view.container, '[role="separator"]');
        pressKey(separator, grow);
        expect(onCommit).toHaveBeenLastCalledWith(limits.default + keyStep);
        pressKey(separator, shrink);
        expect(onCommit).toHaveBeenLastCalledWith(limits.default - keyStep);
      } finally {
        view.unmount();
      }
    },
  );
});
