import { describe, expect, it } from "vitest";

import { passageId } from "./inlineReviewModel";

describe("passage ids", () => {
  it("are distinct slot ids in the renderer's identifier alphabet for any path and block", () => {
    const ids = [
      passageId("p1", "adrs/ADR 001 ä.md", "block-2"),
      passageId("p1", "adrs/ADR_001.md", "block-2"),
      passageId("p1~adrs", "x", "block-2"),
      passageId("p1", "adrs~x", "block-2"),
    ];
    for (const id of ids) expect(id).toMatch(/^[A-Za-z0-9._~-]{1,512}$/);
    expect(new Set(ids).size).toBe(ids.length);
  });
});
