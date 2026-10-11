import { describe, expect, it } from "vitest";

import { markDescription } from "./specificationMarks";

const marks = {
  specification_id: "s",
  mark: "NeedsYou",
  needs_you: 0,
  changes_to_review: 0,
  working: 0,
} as const;

describe("markDescription", () => {
  it("says every count, singular or plural, in the core's priority order", () => {
    expect(markDescription({ ...marks, needs_you: 2, changes_to_review: 1, working: 3 })).toBe(
      "2 discussions need you · 1 discussion has changes to review · Agent working in 3 discussions",
    );
    expect(markDescription({ ...marks, mark: "AgentWorking", working: 1 })).toBe(
      "Agent working in 1 discussion",
    );
    expect(markDescription({ ...marks, mark: "ChangesToReview", changes_to_review: 2 })).toBe(
      "2 discussions have changes to review",
    );
  });
});
