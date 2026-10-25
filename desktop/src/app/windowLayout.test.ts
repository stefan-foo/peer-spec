import { describe, expect, it } from "vitest";

import {
  type SideRegionChoice,
  clampWidth,
  documentMinimum,
  draggableMaximum,
  effectiveLayout,
  navigatorWidth,
  panelWidth,
} from "./windowLayout";

const navigator: SideRegionChoice = { pinned: true, open: true, width: 248 };
const panel: SideRegionChoice = { pinned: true, open: true, width: 360 };

describe("width priority", () => {
  it("keeps both regions pinned at their widths where the document has room", () => {
    for (const width of [1440, 1280, 1200]) {
      const layout = effectiveLayout(width, navigator, panel);
      expect(layout.navigator).toEqual({ pinned: true, width: 248, temporarilyUnpinned: false });
      expect(layout.panel).toEqual({ pinned: true, width: 360, temporarilyUnpinned: false });
      expect(width - 248 - 360).toBeGreaterThanOrEqual(documentMinimum);
    }
  });

  it("floats a pinned panel in design mode at any width and leaves an unpinned one alone", () => {
    const floated = effectiveLayout(1600, navigator, panel, true);
    expect(floated.panel).toEqual({ pinned: false, width: 360, temporarilyUnpinned: true });
    expect(floated.navigator).toEqual({ pinned: true, width: 248, temporarilyUnpinned: false });
    const unpinned = { ...panel, pinned: false };
    expect(effectiveLayout(1600, navigator, unpinned, true).panel.temporarilyUnpinned).toBe(false);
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
    expect(unpinned.navigator).toEqual({ pinned: false, width: 248, temporarilyUnpinned: true });
    expect(unpinned.panel).toEqual({ pinned: true, width: 360, temporarilyUnpinned: false });

    const floating = effectiveLayout(800, navigator, panel);
    expect(floating.navigator.temporarilyUnpinned).toBe(true);
    expect(floating.panel).toEqual({ pinned: false, width: 360, temporarilyUnpinned: true });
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

  it("lets closed and unpinned regions take no room", () => {
    const closedPanel = effectiveLayout(900, navigator, { ...panel, open: false });
    expect(closedPanel.navigator).toEqual({ pinned: true, width: 248, temporarilyUnpinned: false });

    const savedUnpinned = effectiveLayout(900, { ...navigator, pinned: false }, panel);
    expect(savedUnpinned.navigator.temporarilyUnpinned).toBe(false);
    expect(savedUnpinned.panel).toEqual({
      pinned: true,
      width: 900 - documentMinimum,
      temporarilyUnpinned: false,
    });
  });

  it("limits a divider drag so that the document keeps its minimum", () => {
    expect(draggableMaximum(1200, 248, panelWidth)).toBe(392);
    expect(draggableMaximum(2400, 248, panelWidth)).toBe(520);
    expect(draggableMaximum(700, 248, panelWidth)).toBe(300);
    expect(draggableMaximum(2400, 360, navigatorWidth)).toBe(360);
    expect(clampWidth(480, navigatorWidth)).toBe(360);
    expect(clampWidth(720, panelWidth)).toBe(520);
  });
});
