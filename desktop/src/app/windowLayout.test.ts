import { describe, expect, it } from "vitest";

import {
  type SideRegionChoice,
  activeDockRegions,
  clampWidth,
  documentMinimum,
  draggableMaximum,
  effectiveLayout,
  floatingPanelSpace,
  gitHeightMaximum,
  navigatorWidth,
  panelWidth,
} from "./windowLayout";

const navigator: SideRegionChoice = { open: true, width: 248 };
const panel: SideRegionChoice = { open: true, width: 360 };

describe("width priority", () => {
  it("keeps both regions pinned at their widths where the document has room", () => {
    for (const width of [1440, 1280, 1200]) {
      const layout = effectiveLayout(width, navigator, panel);
      expect(layout.navigator).toEqual({ pinned: true, width: 248 });
      expect(layout.panel).toEqual({ pinned: true, width: 360 });
      expect(width - 248 - 360).toBeGreaterThanOrEqual(documentMinimum);
    }
  });

  it("narrows the panel first, then the navigator", () => {
    const panelNarrowed = effectiveLayout(1140, navigator, panel);
    expect(panelNarrowed.panel.width).toBe(1140 - 248 - documentMinimum);
    expect(panelNarrowed.navigator.width).toBe(248);

    const both = effectiveLayout(1080, navigator, panel);
    expect(both.panel.width).toBe(300);
    expect(both.navigator.width).toBe(1080 - 300 - documentMinimum);
    expect(both.navigator.pinned).toBe(true);
  });

  it("then unpins the navigator, keeping its width for the overlay, then floats the panel", () => {
    const unpinned = effectiveLayout(1000, navigator, panel);
    expect(unpinned.navigator).toEqual({ pinned: false, width: 248 });
    expect(unpinned.panel).toEqual({ pinned: true, width: 360 });

    const floating = effectiveLayout(800, navigator, panel);
    expect(floating.navigator.pinned).toBe(false);
    expect(floating.panel).toEqual({ pinned: false, width: 360 });
  });

  it("gives the room back in reverse order as the window widens", () => {
    const widths = [700, 900, 1000, 1080, 1140, 1300];
    const steps = widths.map((width) => effectiveLayout(width, navigator, panel));
    expect(steps.map((step) => [step.navigator.pinned, step.panel.pinned])).toEqual([
      [false, false],
      [false, true],
      [false, true],
      [true, true],
      [true, true],
      [true, true],
    ]);
    expect(steps.at(-1)).toEqual(effectiveLayout(1300, navigator, panel));
  });

  it("lets a closed region take no room", () => {
    const closedPanel = effectiveLayout(900, navigator, { ...panel, open: false });
    expect(closedPanel.navigator).toEqual({ pinned: true, width: 248 });

    const closedNavigator = effectiveLayout(900, { ...navigator, open: false }, panel);
    expect(closedNavigator.panel).toEqual({ pinned: true, width: 900 - documentMinimum });
  });

  it("gives the design the same room whether its floating panel is open or closed", () => {
    for (const width of [760, 900, 1100, 1400]) {
      const open = effectiveLayout(width, navigator, panel, true);
      const closed = effectiveLayout(width, navigator, { ...panel, open: false }, true);
      expect(open).toEqual(closed);
      expect(open.panel).toEqual({ pinned: false, width: 360 });
      expect(open.navigator).toEqual(effectiveLayout(width, navigator, { ...panel, open: false }).navigator);
    }
  });

  it("fits the discussion overlay to the visible workspace and opposite tools", () => {
    expect(floatingPanelSpace(800, 0, 0)).toEqual({ maximum: 736, git: 0 });
    expect(floatingPanelSpace(800, 248, 0)).toEqual({ maximum: 488, git: 0 });
    expect(floatingPanelSpace(1000, 0, 360)).toEqual({ maximum: 576, git: 360 });
    expect(floatingPanelSpace(560, 0, 520)).toEqual({ maximum: 248, git: 248 });
    expect(floatingPanelSpace(2400, 360, 0).maximum).toBe(panelWidth.maximum);
  });

  it("limits a divider drag so that the document keeps its minimum", () => {
    expect(draggableMaximum(1200, 248, panelWidth)).toBe(392);
    expect(draggableMaximum(2400, 248, panelWidth)).toBe(1592);
    expect(draggableMaximum(3840, 248, panelWidth)).toBe(1600);
    expect(draggableMaximum(700, 248, panelWidth)).toBe(300);
    expect(draggableMaximum(2400, 360, navigatorWidth)).toBe(360);
    expect(clampWidth(480, navigatorWidth)).toBe(360);
    expect(clampWidth(720, panelWidth)).toBe(720);
  });
});

it("docks Git beside Projects without moving Projects, then reveals Git when Projects moves away", () => {
  const open = { navigator: true, panel: true, git: true };
  expect(
    activeDockRegions(
      { navigator: "left", panel: "right", git: "left" },
      ["git", "navigator", "panel"],
      open,
    ),
  ).toEqual({ left: "git", right: "panel", bottom: undefined });
  expect(
    activeDockRegions(
      { navigator: "right", panel: "right", git: "left" },
      ["navigator", "git", "panel"],
      open,
    ),
  ).toEqual({ left: "git", right: "navigator", bottom: undefined });
});

it("shows Git at the bottom without displacing either side tool", () => {
  const sides = { navigator: "left", panel: "right", git: "bottom" } as const;
  const order = ["git", "panel", "navigator"] as const;
  const open = { navigator: true, panel: true, git: true };

  expect(activeDockRegions(sides, order, open)).toEqual({ left: "navigator", right: "panel", bottom: "git" });
  expect(activeDockRegions(sides, order, { ...open, git: false })).toEqual({
    left: "navigator",
    right: "panel",
    bottom: undefined,
  });
  expect(gitHeightMaximum(600)).toBe(330);
  expect(gitHeightMaximum(1000)).toBe(480);
});
