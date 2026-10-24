import { describe, expect, it } from "vitest";

import { findCompletionToken } from "./skillToken";

const findSkillToken = (text: string, caret: number) => findCompletionToken(text, caret, ["$"]);

describe("the $ completion token", () => {
  it("finds the token before the caret and the characters after it that continue it", () => {
    expect(findSkillToken("ask $rev", 8)).toMatchObject({ start: 4, end: 8, query: "rev" });
    expect(findSkillToken("ask $review-pr now", 8)).toMatchObject({ start: 4, end: 14, query: "rev" });
    expect(findSkillToken("$", 1)).toMatchObject({ start: 0, end: 1, query: "" });
  });

  it("needs the dollar sign at the start or after whitespace", () => {
    expect(findSkillToken("cost$5", 6)).toBeNull();
    expect(findSkillToken("a\n$x", 4)).toMatchObject({ start: 2, end: 4, query: "x" });
  });

  it("ends at a character a skill name cannot contain", () => {
    expect(findSkillToken("$rev iew", 8)).toBeNull();
    expect(findSkillToken("$re(v", 5)).toBeNull();
    expect(findSkillToken("$a:b.c/d_e-f", 12)?.query).toBe("a:b.c/d_e-f");
  });

  it("counts UTF-16 code units and accepts any letter", () => {
    expect(findSkillToken("\u{1F600} $écrire", 10)).toMatchObject({ start: 3, end: 10, query: "écrire" });
  });

  it("finds nothing without a dollar sign or outside the text", () => {
    expect(findSkillToken("plain", 5)).toBeNull();
    expect(findSkillToken("$x", 5)).toBeNull();
  });
});
