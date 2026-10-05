// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { applyPlatform, detectPlatform } from "./platform";

describe("detectPlatform", () => {
  it("names the supported systems from a user agent", () => {
    expect(detectPlatform("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140")).toBe("windows");
    expect(detectPlatform("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605")).toBe("macos");
    expect(detectPlatform("Mozilla/5.0 (X11; Linux x86_64) Chrome/140")).toBe("linux");
  });

  it("returns nothing for an unknown system instead of guessing", () => {
    expect(detectPlatform("SomethingElse/1.0")).toBeUndefined();
  });
});

describe("applyPlatform", () => {
  it("sets and clears data-platform", () => {
    const root = document.documentElement;
    expect(applyPlatform(root, "Mozilla/5.0 (Windows NT 10.0)")).toBe("windows");
    expect(root.dataset["platform"]).toBe("windows");
    expect(applyPlatform(root, "Unknown")).toBeUndefined();
    expect(root.dataset["platform"]).toBeUndefined();
  });
});
