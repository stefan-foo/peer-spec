import { describe, expect, it } from "vitest";

import {
  browserColumns,
  cardFits,
  clampSideChatSize,
  defaultSideChatSize,
  maximumColumnWidth,
  maximumSideChatSize,
  minimumSideChatSize,
  savedSideChatSize,
} from "./sideChatModel";

describe("where a side chat fits", () => {
  it("floats beside the panel while the room left of it holds the card at its minimum size", () => {
    expect(cardFits("panel", { width: 300, height: 700 })).toBe(true);
    expect(cardFits("panel", { width: 290, height: 700 })).toBe(false);
    expect(cardFits("panel", { width: 600, height: 330 })).toBe(false);
  });

  it("floats over a discussion window only while part of the parent stays uncovered", () => {
    expect(cardFits("window", { width: 520, height: 600 })).toBe(true);
    // The smallest windows would hide the whole thread under the card.
    expect(cardFits("window", { width: 400, height: 600 })).toBe(false);
    expect(cardFits("window", { width: 800, height: 340 })).toBe(false);
  });
});

describe("the size of a side chat", () => {
  it("is 320 by 480 at first, never below 280 by 320, and never taller than its area less the insets", () => {
    expect(clampSideChatSize(defaultSideChatSize, { width: 1200, height: 900 })).toEqual({
      width: 320,
      height: 480,
    });
    expect(clampSideChatSize({ width: 100, height: 100 }, { width: 1200, height: 900 })).toEqual(
      minimumSideChatSize,
    );
    expect(clampSideChatSize({ width: 320, height: 800 }, { width: 1200, height: 600 }).height).toBe(576);
  });

  it("is saved within the range the core keeps, in whole pixels", () => {
    expect(savedSideChatSize({ width: 400.4, height: 500 })).toEqual({ width: 400, height: 500 });
    expect(savedSideChatSize({ width: 5000, height: 5000 })).toEqual(maximumSideChatSize);
    expect(savedSideChatSize({ width: 10, height: 10 })).toEqual(minimumSideChatSize);
  });
});

describe("the expanded browser's side chat column", () => {
  it("takes the margin of the centred reading column without moving it when the margin is wide enough", () => {
    expect(browserColumns(1600, 600, 320)).toEqual({ fits: true, parentPaddingEnd: 0 });
  });

  it("moves the reading column left, taking the column's width off its end, when the margin is too narrow", () => {
    expect(browserColumns(900, 600, 320)).toEqual({ fits: true, parentPaddingEnd: 320 });
  });

  it("stacks the side chat when the reading column would fall below its minimum width", () => {
    // 360 px of reading column plus its two gutters beside the column.
    expect(browserColumns(392 + 320, 600, 320).fits).toBe(true);
    expect(browserColumns(391 + 320, 600, 320).fits).toBe(false);
    expect(maximumColumnWidth(1000)).toBe(608);
  });
});
