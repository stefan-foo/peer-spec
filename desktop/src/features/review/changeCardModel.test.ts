import { describe, expect, it } from "vitest";

import type { ProposalDiffRow, ProposalOverview } from "../../generated/bindings";
import { changeCardModel } from "./changeCardModel";
import { reviewPresentation, wholeFile, wholeFilePresentation } from "./reviewFixtures";

const removed: ProposalDiffRow = {
  kind: "Removed",
  source: "Old",
  before_line_number: 1,
  after_line_number: null,
  line_ending: "Lf",
};

function withOverview(overview: ProposalOverview | null) {
  return { ...reviewPresentation(), overview };
}

describe("the change card of a suggestion", () => {
  it("shows the core's file, innermost section, rows and counts", () => {
    const model = changeCardModel(
      withOverview({
        relative_path: "requirements.md",
        section: ["Plan", "Scope", "Limits"],
        added: 12,
        removed: 4,
        excerpt: [removed],
      }),
    );
    expect(model).toEqual({
      file: "requirements.md",
      section: "Limits",
      sectionPath: "Plan › Scope › Limits",
      otherFiles: 0,
      kind: null,
      excerpt: [removed],
      removed: 4,
      added: 12,
    });
  });

  it("has no section before the first heading", () => {
    const model = changeCardModel(
      withOverview({ relative_path: "requirements.md", section: [], added: 1, removed: 0, excerpt: [] }),
    );
    expect(model?.section).toBeNull();
  });

  it("names a whole-file change and counts the other files, a rename once", () => {
    const presentation = wholeFilePresentation([
      wholeFile("Added", "notes.md"),
      wholeFile("Deleted", "old.md"),
      wholeFile("Added", "new.md", { renamedFrom: "old.md" }),
    ]);
    const model = changeCardModel(presentation);
    expect(model).toMatchObject({ file: "notes.md", otherFiles: 1, kind: "New file" });
  });

  it("is absent without the core's overview", () => {
    expect(changeCardModel(withOverview(null))).toBeNull();
    expect(changeCardModel(reviewPresentation("p1", "c1", []))).toBeNull();
  });
});
