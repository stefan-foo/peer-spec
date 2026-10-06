import { describe, expect, it } from "vitest";

import { formatBytes } from "./formatBytes";

/** The number and unit are separated by a no-break space. */
const nbsp = " ";

describe("formatBytes", () => {
  it("uses decimal units like the native Storage settings", () => {
    expect(formatBytes(0)).toBe(`0${nbsp}bytes`);
    expect(formatBytes(1)).toBe(`1${nbsp}byte`);
    expect(formatBytes(999)).toBe(`999${nbsp}bytes`);
    expect(formatBytes(12_345)).toBe(`12${nbsp}KB`);
    expect(formatBytes(1_500_000)).toBe(`1.5${nbsp}MB`);
    expect(formatBytes(2_340_000_000)).toBe(`2.3${nbsp}GB`);
  });

  it("rounds kilobytes to whole numbers", () => {
    expect(formatBytes(999_400)).toBe(`999${nbsp}KB`);
  });
});
