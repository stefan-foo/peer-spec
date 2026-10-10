import { describe, expect, it } from "vitest";

import { nextIndexForKey } from "./indexNavigation";

const list = { axes: "vertical", wrap: false } as const;
const group = { axes: "both", wrap: true } as const;

describe("nextIndexForKey", () => {
  it("moves down and up without wrapping in a list", () => {
    expect(nextIndexForKey("ArrowDown", 0, 3, list)).toBe(1);
    expect(nextIndexForKey("ArrowDown", 2, 3, list)).toBe(2);
    expect(nextIndexForKey("ArrowUp", 2, 3, list)).toBe(1);
    expect(nextIndexForKey("ArrowUp", 0, 3, list)).toBe(0);
  });

  it("wraps around in a group", () => {
    expect(nextIndexForKey("ArrowRight", 2, 3, group)).toBe(0);
    expect(nextIndexForKey("ArrowLeft", 0, 3, group)).toBe(2);
  });

  it("jumps to the ends with Home and End", () => {
    expect(nextIndexForKey("Home", 2, 3, list)).toBe(0);
    expect(nextIndexForKey("End", 0, 3, list)).toBe(2);
  });

  it("starts at the first item going forward and the last going backward when nothing is current", () => {
    expect(nextIndexForKey("ArrowDown", -1, 3, list)).toBe(0);
    expect(nextIndexForKey("ArrowUp", -1, 3, list)).toBe(2);
  });

  it("ignores horizontal arrows in a vertical list and unrelated keys", () => {
    expect(nextIndexForKey("ArrowRight", 0, 3, list)).toBeUndefined();
    expect(nextIndexForKey("a", 0, 3, list)).toBeUndefined();
  });

  it("does nothing without items", () => {
    expect(nextIndexForKey("ArrowDown", -1, 0, list)).toBeUndefined();
  });
});
