import { describe, expect, it } from "vitest";

import { parseInlineSlots } from "./inlineSlotPlacement";

describe("inline slot host geometry", () => {
  it("retains full negative and offscreen rectangles without shifting controls", () => {
    expect(
      parseInlineSlots({
        generation: "7",
        viewportWidth: 500,
        viewportHeight: 1000,
        slots: [{ id: "slot", x: -10, y: 1200, width: 400, height: 30 }],
      }),
    ).toEqual({ generation: "7", slots: [{ id: "slot", left: -10, top: 1200, width: 400, height: 30 }] });
  });
  it("does not invent a placement from a missing or malformed report", () => {
    expect(parseInlineSlots(null)).toBeNull();
    expect(
      parseInlineSlots({ generation: "7", slots: [{ id: "slot", x: 0, y: NaN, width: 1, height: 30 }] }),
    ).toBeNull();
  });
});
