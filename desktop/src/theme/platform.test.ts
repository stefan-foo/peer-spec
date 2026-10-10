// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { applyPlatform, detectPlatform, fileManagerLabel, shortcutLabel } from "./platform";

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

describe("shortcutLabel", () => {
  it("spells shortcuts with the platform's modifiers", () => {
    expect(shortcutLabel({ key: "o", shift: true }, "windows")).toBe("Ctrl+Shift+O");
    expect(shortcutLabel({ key: "f", alt: true }, "linux")).toBe("Ctrl+Alt+F");
    expect(shortcutLabel({ key: "o", shift: true }, "macos")).toBe("⇧⌘O");
    expect(shortcutLabel({ key: "f", alt: true, shift: true }, "macos")).toBe("⌥⇧⌘F");
  });

  it("names the Enter key as each keyboard does", () => {
    expect(shortcutLabel({ key: "enter" }, "macos")).toBe("⌘Return");
    expect(shortcutLabel({ key: "enter" }, "windows")).toBe("Ctrl+Enter");
  });
});

describe("fileManagerLabel", () => {
  it("uses OS file manager names", () => {
    expect(fileManagerLabel("windows")).toBe("Reveal in Explorer");
    expect(fileManagerLabel("macos")).toBe("Reveal in Finder");
    expect(fileManagerLabel("linux")).toBe("Reveal in file manager");
  });
});
