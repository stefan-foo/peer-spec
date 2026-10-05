import { describe, expect, it } from "vitest";

import { listHeight, placePopup } from "./skillPopupLayout";

const viewport = { width: 1000, height: 800 };

describe("placePopup", () => {
  const field = { left: 100, top: 600, width: 500, height: 70 };

  it("goes above the field, lined up with the caret, narrower than the field by the inset", () => {
    const frame = placePopup(field, 250, viewport, 200);
    expect(frame).toEqual({
      left: 250,
      top: 600 - 6 - 200,
      width: 500 - 150 - 4,
      height: 200,
      placement: "above",
    });
  });

  it("keeps at least 300 px of the field's width for the list", () => {
    const frame = placePopup(field, 590, viewport, 100);
    expect(frame?.left).toBe(300);
    expect(frame?.width).toBe(296);
  });

  it("starts at the field's edge when the field is narrow", () => {
    const frame = placePopup({ ...field, width: 300 }, 250, viewport, 100);
    expect(frame?.left).toBe(100);
    expect(frame?.width).toBe(296);
  });

  it("goes below when above is cramped and below has more room", () => {
    const high = { left: 100, top: 90, width: 500, height: 70 };
    const frame = placePopup(high, 100, viewport, 200);
    expect(frame?.placement).toBe("below");
    expect(frame?.top).toBe(90 + 70 + 6);
  });

  it("shrinks to the room it has and hides when under 24 px would show", () => {
    expect(
      placePopup({ left: 100, top: 20, width: 500, height: 70 }, 100, { width: 1000, height: 110 }, 200),
    ).toBeNull();
    const frame = placePopup(
      { left: 100, top: 100, width: 500, height: 70 },
      100,
      { width: 1000, height: 200 },
      200,
    );
    expect(frame?.placement).toBe("above");
    expect(frame?.height).toBe(100 - 6 - 8);
  });

  it("stays inside the window", () => {
    const frame = placePopup({ left: 700, top: 600, width: 400, height: 70 }, 900, viewport, 100);
    expect((frame?.left ?? 0) + (frame?.width ?? 0)).toBeLessThanOrEqual(1000 - 8);
  });
});

describe("listHeight", () => {
  it("fits the rows, with room for the empty message and a maximum before it scrolls", () => {
    expect(listHeight(0, false)).toBe(56);
    expect(listHeight(2, false)).toBe(2 * 48 + 8);
    expect(listHeight(2, true)).toBe(2 * 48 + 8 + 44);
    expect(listHeight(30, false)).toBe(260);
  });
});
