import { describe, expect, it } from "vitest";

import { pluralize } from "./pluralize";

describe("pluralize", () => {
  it("uses the singular only for one", () => {
    expect(pluralize(1, "discussion")).toBe("1 discussion");
    expect(pluralize(0, "discussion")).toBe("0 discussions");
    expect(pluralize(2, "discussion")).toBe("2 discussions");
  });

  it("uses a given irregular plural", () => {
    expect(pluralize(1, "search", "searches")).toBe("1 search");
    expect(pluralize(3, "search", "searches")).toBe("3 searches");
  });
});
