import { describe, expect, it } from "vitest";

import { nextRegionIndex } from "./regionCycle";

describe("F6 region cycling", () => {
  it("moves to the next region and wraps around in both directions", () => {
    expect(nextRegionIndex(0, 5, 1)).toBe(1);
    expect(nextRegionIndex(4, 5, 1)).toBe(0);
    expect(nextRegionIndex(0, 5, -1)).toBe(4);
  });

  it("starts at the first region (Shift+F6: the last) when the focus is in none", () => {
    expect(nextRegionIndex(-1, 3, 1)).toBe(0);
    expect(nextRegionIndex(-1, 3, -1)).toBe(2);
    expect(nextRegionIndex(-1, 0, 1)).toBe(-1);
  });
});
