import { describe, expect, it } from "vitest";

import { changesOrder, dropGap, gapPosition, stepGap } from "./projectReorder";

// Three projects of 28 px; the second is expanded with 72 px of children.
const projects = [
  { top: 0, headerBottom: 28, bottom: 28 },
  { top: 28, headerBottom: 56, bottom: 128 },
  { top: 128, headerBottom: 156, bottom: 156 },
];

describe("dropGap", () => {
  it("inserts before a project in the upper half of its row and after it in the lower half", () => {
    expect(dropGap(projects, 5)).toBe(0);
    expect(dropGap(projects, 20)).toBe(1);
    expect(dropGap(projects, 30)).toBe(1);
    expect(dropGap(projects, 50)).toBe(2);
  });

  it("drops after an expanded project when the pointer is over its children", () => {
    expect(dropGap(projects, 90)).toBe(2);
  });

  it("clamps above the first project and below the last", () => {
    expect(dropGap(projects, -10)).toBe(0);
    expect(dropGap(projects, 400)).toBe(3);
  });
});

describe("gapPosition", () => {
  it("puts the line at the top of the next project, or the end of the last", () => {
    expect(gapPosition(projects, 1)).toBe(28);
    expect(gapPosition(projects, 2)).toBe(128);
    expect(gapPosition(projects, 3)).toBe(156);
  });
});

describe("changesOrder", () => {
  it("ignores drops beside the dragged project", () => {
    expect(changesOrder(1, 1)).toBe(false);
    expect(changesOrder(1, 2)).toBe(false);
    expect(changesOrder(1, 0)).toBe(true);
    expect(changesOrder(1, 3)).toBe(true);
  });
});

describe("stepGap", () => {
  it("moves one place with the same gaps as the pointer", () => {
    expect(stepGap(1, 3, "up")).toBe(0);
    expect(stepGap(1, 3, "down")).toBe(3);
    expect(changesOrder(1, 3)).toBe(true);
  });

  it("has no step beyond the ends", () => {
    expect(stepGap(0, 3, "up")).toBeUndefined();
    expect(stepGap(2, 3, "down")).toBeUndefined();
  });
});
