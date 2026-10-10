import { describe, expect, it } from "vitest";

import { clampSize, sizeAfterDrag, sizeAfterKey } from "./splitMath";

const base = {
  shiftKey: false,
  orientation: "horizontal",
  direction: 1,
  size: 300,
  min: 250,
  max: 440,
  defaultSize: 310,
} as const;

describe("clampSize", () => {
  it("limits to the minimum and the maximum", () => {
    expect(clampSize(100, 250, 440)).toBe(250);
    expect(clampSize(900, 250, 440)).toBe(440);
    expect(clampSize(900, 250, undefined)).toBe(900);
  });
});

describe("sizeAfterKey", () => {
  it("grows a leading pane with the end arrow and shrinks it with the start arrow", () => {
    expect(sizeAfterKey({ ...base, key: "ArrowRight" })).toBe(310);
    expect(sizeAfterKey({ ...base, key: "ArrowLeft" })).toBe(290);
  });

  it("inverts the direction for a trailing pane", () => {
    expect(sizeAfterKey({ ...base, direction: -1, key: "ArrowRight" })).toBe(290);
  });

  it("uses vertical arrows for a vertical split", () => {
    expect(sizeAfterKey({ ...base, orientation: "vertical", key: "ArrowDown" })).toBe(310);
    expect(sizeAfterKey({ ...base, orientation: "vertical", key: "ArrowRight" })).toBeUndefined();
  });

  it("takes larger steps with Shift and stays within the limits", () => {
    expect(sizeAfterKey({ ...base, shiftKey: true, key: "ArrowRight" })).toBe(350);
    expect(sizeAfterKey({ ...base, size: 438, key: "ArrowRight" })).toBe(440);
  });

  it("moves to the limits and restores the default", () => {
    expect(sizeAfterKey({ ...base, key: "Home" })).toBe(250);
    expect(sizeAfterKey({ ...base, key: "End" })).toBe(440);
    expect(sizeAfterKey({ ...base, key: "Enter" })).toBe(310);
  });

  it("ignores other keys", () => {
    expect(sizeAfterKey({ ...base, key: "a" })).toBeUndefined();
  });
});

describe("sizeAfterDrag", () => {
  it("applies the pointer movement in the pane's direction and clamps", () => {
    expect(sizeAfterDrag({ startSize: 300, delta: 40, direction: 1, min: 250, max: 440 })).toBe(340);
    expect(sizeAfterDrag({ startSize: 300, delta: 40, direction: -1, min: 250, max: 440 })).toBe(260);
    expect(sizeAfterDrag({ startSize: 300, delta: -200, direction: 1, min: 250, max: 440 })).toBe(250);
  });
});
