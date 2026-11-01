import { describe, expect, it } from "vitest";

import { composerHeight } from "./composerHeight";

describe("composerHeight", () => {
  const line = 17;
  const padding = 16;

  it("is three lines tall for little or no text", () => {
    expect(composerHeight(0, line, padding)).toEqual({ height: 3 * line + padding, scrolls: false });
    expect(composerHeight(line, line, padding)).toEqual({ height: 3 * line + padding, scrolls: false });
  });

  it("grows by whole lines", () => {
    expect(composerHeight(5 * line, line, padding)).toEqual({ height: 5 * line + padding, scrolls: false });
    expect(composerHeight(5 * line + 3, line, padding)).toEqual({
      height: 6 * line + padding,
      scrolls: false,
    });
  });

  it("does not scroll when a fractional line height leaves the rounded content a pixel fraction taller", () => {
    // Three lines of 16.9 px are 50.7 px, which the browser reports as a scroll height of 51.
    expect(composerHeight(51, 16.9, padding).scrolls).toBe(false);
  });

  it("stops at fifteen lines, where the text scrolls", () => {
    expect(composerHeight(15 * line, line, padding)).toEqual({ height: 15 * line + padding, scrolls: false });
    expect(composerHeight(40 * line, line, padding)).toEqual({ height: 15 * line + padding, scrolls: true });
  });
});
