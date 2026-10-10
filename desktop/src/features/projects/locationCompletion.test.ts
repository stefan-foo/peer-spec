import { describe, expect, it } from "vitest";

import { completionFor, sharedPrefix } from "./locationCompletion";

describe("completionFor", () => {
  it("does nothing when no folder matches", () => {
    expect(completionFor("zz", [])).toEqual({ kind: "none" });
  });

  it("completes a single match with its trailing slash, ready to continue into it", () => {
    expect(completionFor("sp", ["specs/"])).toEqual({ kind: "complete", value: "specs/" });
  });

  it("completes the shared prefix first, then offers the choices", () => {
    const candidates = ["docs/api/", "docs/apps/"];
    expect(completionFor("d", candidates)).toEqual({ kind: "complete", value: "docs/ap" });
    expect(completionFor("docs/ap", candidates)).toEqual({ kind: "choose", choices: candidates });
  });
});

describe("sharedPrefix", () => {
  it("is empty without candidates and the whole text for one", () => {
    expect(sharedPrefix([])).toBe("");
    expect(sharedPrefix(["specs/"])).toBe("specs/");
  });
});
