import { describe, expect, it } from "vitest";

import { matchesQuery, normalizedQuery, sectionMatches } from "./settingsSearch";

describe("settings search", () => {
  it("matches names case-insensitively and lists a section by its title or any of its settings", () => {
    const query = normalizedQuery("  Conflict ");
    expect(query).toBe("conflict");
    expect(matchesQuery(query, "Conflict handling")).toBe(true);
    expect(sectionMatches(query, "Agent", ["Models", "Conflict handling"])).toBe(true);
    expect(sectionMatches(query, "General", ["Appearance", "Reading"])).toBe(false);
    expect(sectionMatches("", "General", [])).toBe(true);
  });
});
