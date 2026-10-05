import { describe, expect, it } from "vitest";

import { parseAppearancePreference, resolveTheme } from "./appearance";

describe("resolveTheme", () => {
  it("follows the system appearance when the preference is system", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
  });

  it("keeps an explicit preference whatever the system prefers", () => {
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });
});

describe("parseAppearancePreference", () => {
  it("accepts the known preferences", () => {
    expect(parseAppearancePreference("system")).toBe("system");
    expect(parseAppearancePreference("light")).toBe("light");
    expect(parseAppearancePreference("dark")).toBe("dark");
  });

  it("refuses unknown values instead of falling back to a default", () => {
    expect(parseAppearancePreference("Dark")).toBeUndefined();
    expect(parseAppearancePreference("")).toBeUndefined();
  });
});
