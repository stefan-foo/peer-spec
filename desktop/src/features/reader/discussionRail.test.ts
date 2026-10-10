import { describe, expect, it } from "vitest";

import { marginRoom, railLayout, railSizes, stackedTops } from "./discussionRail";

describe("the discussion rail's place beside the text", () => {
  it("measures the margin right of the 720 px text column", () => {
    // 1200 px of reader at actual size: an 844 px column (720 + 64 + 60) centred, its text ending 60 px early.
    expect(marginRoom(1200, 1)).toBe(1200 - ((1200 + 844) / 2 - 60));
    // A reader narrower than the column: the text ends at the column's right padding.
    expect(marginRoom(600, 1)).toBe(30);
    expect(marginRoom(0, 1)).toBe(0);
  });

  it("shows titled entries in a wide margin without reaching into the text", () => {
    const width = 1200;
    const layout = railLayout(width, 1);
    expect(layout.mode).toBe("entries");
    expect(layout.width).toBeLessThanOrEqual(railSizes.entriesWidth);
    expect(layout.left).toBeGreaterThanOrEqual(width - marginRoom(width, 1) + railSizes.gap);
    expect(layout.left + layout.width).toBeLessThanOrEqual(width - railSizes.gap);
  });

  it("narrows to markers where the margin is narrow, as at 1200 x 800 or magnified", () => {
    for (const [width, zoom] of [
      [905, 1],
      [1205, 1.44],
      [500, 1],
    ] as const) {
      const layout = railLayout(width, zoom);
      expect(layout.mode).toBe("markers");
      expect(layout.width).toBe(railSizes.markersWidth);
      // The markers stay within the margin.
      expect(layout.left).toBeGreaterThanOrEqual(width - marginRoom(width, zoom));
    }
  });

  it("stacks entries that would overlap below the one before, in document order", () => {
    expect(stackedTops([100, 110, 400, 405], 26, 4, 32)).toEqual([100, 130, 400, 430]);
    // Never above the header.
    expect(stackedTops([0, 10], 22, 4, 32)).toEqual([32, 58]);
  });
});
