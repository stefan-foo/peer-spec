import { describe, expect, it } from "vitest";

import { composerHeight } from "./composerHeight";

describe("composerHeight", () => {
  const line = 17;
  const padding = 16;

  it("is two lines tall for little or no text", () => {
    expect(composerHeight(0, line, padding, false)).toBe(2 * line + padding);
    expect(composerHeight(line, line, padding, false)).toBe(2 * line + padding);
  });

  it("is one line tall while the skill popup is open", () => {
    expect(composerHeight(line, line, padding, true)).toBe(line + padding);
  });

  it("grows by whole lines", () => {
    expect(composerHeight(5 * line, line, padding, false)).toBe(5 * line + padding);
    expect(composerHeight(5 * line + 3, line, padding, false)).toBe(6 * line + padding);
  });

  it("stops at fifteen lines, where the text scrolls", () => {
    expect(composerHeight(15 * line, line, padding, false)).toBe(15 * line + padding);
    expect(composerHeight(40 * line, line, padding, false)).toBe(15 * line + padding);
  });
});
