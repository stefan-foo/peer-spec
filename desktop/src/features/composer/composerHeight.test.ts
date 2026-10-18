import { describe, expect, it } from "vitest";

import { composerHeight } from "./composerHeight";

describe("composerHeight", () => {
  const line = 17;
  const padding = 16;

  it("is three lines tall for little or no text", () => {
    expect(composerHeight(0, line, padding)).toBe(3 * line + padding);
    expect(composerHeight(line, line, padding)).toBe(3 * line + padding);
  });

  it("grows by whole lines", () => {
    expect(composerHeight(5 * line, line, padding)).toBe(5 * line + padding);
    expect(composerHeight(5 * line + 3, line, padding)).toBe(6 * line + padding);
  });

  it("stops at fifteen lines, where the text scrolls", () => {
    expect(composerHeight(15 * line, line, padding)).toBe(15 * line + padding);
    expect(composerHeight(40 * line, line, padding)).toBe(15 * line + padding);
  });
});
