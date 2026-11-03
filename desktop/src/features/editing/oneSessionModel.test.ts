import { describe, expect, it } from "vitest";
import { job } from "./editingFixtures";
import { ordinal, sessionJobLabel } from "./oneSessionModel";

describe("One session place", () => {
  it("words the core position of a queued request and of the active one", () => {
    const running = job("edit", { state: "Running", session_position: 1 });
    const queued = job("ask", { session_position: 2 });
    expect(sessionJobLabel(queued)).toBe("In session · 2nd in line");
    expect(sessionJobLabel(running)).toBe("In session · working");
  });
  it("words ordinals correctly across teens", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21].map(ordinal)).toEqual([
      "1st",
      "2nd",
      "3rd",
      "4th",
      "11th",
      "12th",
      "13th",
      "21st",
    ]);
  });
});
