import { describe, expect, it } from "vitest";

import type { ProposalDiffRow } from "../../generated/bindings";
import { changeCardExcerptLimit, changeCardModel } from "./changeCardModel";
import { reviewPresentation, wholeFile } from "./reviewFixtures";

function row(kind: ProposalDiffRow["kind"], source: string): ProposalDiffRow {
  return {
    kind,
    source,
    before_line_number: kind === "Added" ? null : 1,
    after_line_number: kind === "Removed" ? null : 1,
    line_ending: "Lf",
  };
}

function withRows(rows: ProposalDiffRow[]) {
  const presentation = reviewPresentation();
  const [file] = presentation.detail.files;
  const [block] = file?.blocks ?? [];
  if (file === undefined || block === undefined) throw new Error("fixture has a block");
  block.rows = rows;
  return presentation.detail;
}

describe("the change card of a suggestion", () => {
  it("shows the first file with its removed and added lines and their count", () => {
    const model = changeCardModel(
      withRows([row("Context", "Keep"), row("Removed", "Old"), row("Added", "New"), row("Added", "More")]),
    );
    expect(model).toMatchObject({ file: "requirements.md", otherFiles: 0, kind: null, removed: 1, added: 2 });
    expect(model?.excerpt.map((line) => line.source)).toEqual(["Old", "New", "More"]);
  });

  it("caps the excerpt but counts every changed line", () => {
    const rows = Array.from({ length: 10 }, (_, index) => row("Added", `Line ${String(index)}`));
    const model = changeCardModel(withRows(rows));
    expect(model?.excerpt).toHaveLength(changeCardExcerptLimit);
    expect(changeCardExcerptLimit).toBe(6);
    expect(model?.excerpt.at(-1)?.source).toBe("Line 5");
    expect(model?.added).toBe(10);
  });

  it("names a whole-file change without lines and counts the other files", () => {
    const presentation = reviewPresentation("p1", "c1", [
      { path: "requirements.md", spans: [2] },
      { path: "design.md", spans: [3] },
    ]);
    presentation.detail.files.unshift(wholeFile("Added", "notes.md"));
    const model = changeCardModel(presentation.detail);
    expect(model).toMatchObject({ file: "notes.md", otherFiles: 2, kind: "New file", excerpt: [] });
  });

  it("is absent for a suggestion without files", () => {
    const presentation = reviewPresentation("p1", "c1", []);
    expect(changeCardModel(presentation.detail)).toBeNull();
  });
});
