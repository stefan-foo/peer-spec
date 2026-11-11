import { describe, expect, it } from "vitest";

import { type RibbonEnds, ribbonGeometry } from "./tetherRibbon";

/** A pin at 400–420 × 300–320 in a reader of 0–700 × 100–900, quoting into a panel at 720–1080. */
const ends: RibbonEnds = {
  pin: { left: 400, top: 300, right: 420, bottom: 320 },
  reader: { left: 0, top: 100, right: 700, bottom: 900 },
  columnRight: 600,
  quote: { left: 740, top: 160, right: 1060, bottom: 220 },
  panel: { left: 720, top: 60, right: 1080, bottom: 900 },
  side: "right",
};

/** The numbers of an SVG path, in order. */
function numbers(path: string): number[] {
  return Array.from(path.matchAll(/-?\d+(?:\.\d+)?/g), (match) => Number(match[0]));
}

describe("discussion tether ribbon", () => {
  it("leaves the right of the pin at its height and widens to the quote's full height", () => {
    const ribbon = ribbonGeometry(ends);
    expect(ribbon).not.toBeNull();
    if (ribbon === null) return;
    // From the pin's right side (3 px under it), 1 px inside its top, to 2 px before the quote's top.
    // The control points reach half the gap with horizontal tangents.
    expect(numbers(ribbon.upperRim)).toEqual([417, 301, 417 + 160.5, 301, 738 - 160.5, 160, 738, 160]);
    expect(numbers(ribbon.lowerRim)).toEqual([417, 319, 577.5, 319, 577.5, 220, 738, 220]);
    expect(ribbon.band.startsWith(ribbon.upperRim)).toBe(true);
    expect(ribbon.band.endsWith("Z")).toBe(true);
    expect([ribbon.x1, ribbon.x2, ribbon.edge]).toEqual([417, 738, false]);
    // The pin and its ring are left clear, so the pin sits on the ribbon's start.
    expect(ribbon.pinClearance).toEqual({ x: 410, y: 310, radius: 13.5 });
  });

  it("keeps the curves' reach at least 24 px over a short gap", () => {
    const ribbon = ribbonGeometry({ ...ends, pin: { left: 680, top: 300, right: 700, bottom: 320 } });
    expect(numbers(ribbon?.upperRim ?? "")).toEqual([697, 301, 721, 301, 714, 160, 738, 160]);
  });

  it("leaves the pin toward a panel on the left and meets the quote's right edge", () => {
    const left: RibbonEnds = {
      ...ends,
      reader: { left: 360, top: 100, right: 1060, bottom: 900 },
      pin: { left: 760, top: 300, right: 780, bottom: 320 },
      columnRight: 960,
      panel: { left: 0, top: 60, right: 360, bottom: 900 },
      quote: { left: 20, top: 160, right: 340, bottom: 220 },
      side: "left",
    };
    const ribbon = ribbonGeometry(left);
    expect(numbers(ribbon?.upperRim ?? "")).toEqual([763, 301, 552.5, 301, 552.5, 160, 342, 160]);
    expect(ribbon?.pinClearance).toEqual({ x: 770, y: 310, radius: 13.5 });
    const above = ribbonGeometry({ ...left, pin: { ...left.pin, top: 40, bottom: 60 } });
    expect(numbers(above?.upperRim ?? "").slice(0, 2)).toEqual([360, 100]);
  });

  it("leaves a pin scrolled above or below the reader as a sliver at that edge, from the column's right", () => {
    const above = ribbonGeometry({ ...ends, pin: { left: 400, top: 40, right: 420, bottom: 60 } });
    expect(above?.edge).toBe(true);
    expect(above?.pinClearance).toBeNull();
    expect(numbers(above?.upperRim ?? "").slice(0, 2)).toEqual([604, 100]);
    expect(numbers(above?.lowerRim ?? "").slice(0, 2)).toEqual([604, 103]);
    const below = ribbonGeometry({ ...ends, pin: { left: 400, top: 950, right: 420, bottom: 970 } });
    expect(numbers(below?.upperRim ?? "").slice(0, 2)).toEqual([604, 897]);
    expect(numbers(below?.lowerRim ?? "").slice(0, 2)).toEqual([604, 900]);
  });

  it("cuts a pin partly out of view at the reader's edge", () => {
    const ribbon = ribbonGeometry({ ...ends, pin: { left: 400, top: 92, right: 420, bottom: 112 } });
    expect(ribbon?.edge).toBe(false);
    expect(numbers(ribbon?.upperRim ?? "").slice(0, 2)).toEqual([417, 100]);
    expect(numbers(ribbon?.lowerRim ?? "").slice(0, 2)).toEqual([417, 111]);
  });

  it("meets only the visible part of a quote, and draws nothing for a quote out of view", () => {
    const tall = ribbonGeometry({ ...ends, quote: { left: 740, top: 20, right: 1060, bottom: 2000 } });
    expect(numbers(tall?.upperRim ?? "").slice(-1)).toEqual([60]);
    expect(numbers(tall?.lowerRim ?? "").slice(-1)).toEqual([900]);
    expect(ribbonGeometry({ ...ends, quote: { left: 740, top: 950, right: 1060, bottom: 1000 } })).toBeNull();
  });

  it("draws nothing for a pin outside the reader horizontally or a quote not to its right", () => {
    expect(ribbonGeometry({ ...ends, pin: { left: 710, top: 300, right: 730, bottom: 320 } })).toBeNull();
    expect(ribbonGeometry({ ...ends, pin: { left: -30, top: 300, right: -10, bottom: 320 } })).toBeNull();
    expect(ribbonGeometry({ ...ends, quote: { left: 300, top: 160, right: 600, bottom: 220 } })).toBeNull();
  });
});
