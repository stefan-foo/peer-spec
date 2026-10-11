import { describe, expect, it } from "vitest";

import { ImeGuard } from "./imeGuard";

const key = (timeStamp: number, init: Partial<{ isComposing: boolean; keyCode: number }> = {}) => ({
  isComposing: false,
  keyCode: 13,
  timeStamp,
  ...init,
});

describe("ImeGuard", () => {
  it("lets a plain Enter through", () => {
    const guard = new ImeGuard();
    expect(guard.owns(key(1000))).toBe(false);
  });

  it("owns every key while a composition is in progress", () => {
    const guard = new ImeGuard();
    guard.start();
    expect(guard.isComposing).toBe(true);
    expect(guard.owns(key(1000))).toBe(true);
  });

  it("owns the key Chromium marks as composing", () => {
    const guard = new ImeGuard();
    expect(guard.owns(key(1000, { isComposing: true }))).toBe(true);
    expect(guard.owns(key(1000, { keyCode: 229 }))).toBe(true);
  });

  it("owns the Enter that WebKit delivers just after the composition ended, but not a later one", () => {
    const guard = new ImeGuard();
    guard.start();
    guard.end(2000);
    expect(guard.isComposing).toBe(false);
    expect(guard.owns(key(2003))).toBe(true);
    expect(guard.owns(key(2400))).toBe(false);
  });
});
