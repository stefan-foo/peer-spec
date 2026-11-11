// @vitest-environment happy-dom
import { createElement as h, createRef } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey, query } from "../components/mountForTest";
import { keyStep } from "../components/splitMath";
import { RegionDivider } from "./RegionDivider";
import { navigatorWidth, panelWidth } from "./windowLayout";

describe("resizing side regions", () => {
  it.each([
    { region: "panel", side: "left", grow: "ArrowRight", shrink: "ArrowLeft", limits: panelWidth },
    { region: "navigator", side: "right", grow: "ArrowLeft", shrink: "ArrowRight", limits: navigatorWidth },
  ] as const)("grows the $region on the $side toward the document", ({ region, side, grow, shrink, limits }) => {
    const onCommit = vi.fn();
    const view = mount(h(RegionDivider, {
      label: "Region width",
      region,
      side,
      width: limits.default,
      limits,
      maximum: limits.maximum,
      property: "--region-width",
      target: createRef<HTMLElement>(),
      onCommit,
    }));
    try {
      const separator = query(view.container, '[role="separator"]');
      pressKey(separator, grow);
      expect(onCommit).toHaveBeenLastCalledWith(limits.default + keyStep);
      pressKey(separator, shrink);
      expect(onCommit).toHaveBeenLastCalledWith(limits.default - keyStep);
    } finally {
      view.unmount();
    }
  });
});
