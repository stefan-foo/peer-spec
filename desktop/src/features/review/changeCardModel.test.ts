import { describe, expect, it } from "vitest";

import type { ProposalDiffRow, ProposalOverview, ProposalPresentation } from "../../generated/bindings";
import { changeCardModel } from "./changeCardModel";
import { reviewPresentation, wholeFile, wholeFilePresentation } from "./reviewFixtures";

const removed: ProposalDiffRow = {
  kind: "Removed",
  source: "Old",
  before_line_number: 1,
  after_line_number: null,
  line_ending: "Lf",
};
const added: ProposalDiffRow = {
  ...removed,
  kind: "Added",
  source: "New",
  before_line_number: null,
  after_line_number: 1,
};

function withOverview(overview: ProposalOverview | null): ProposalPresentation {
  return { ...reviewPresentation(), overview };
}

/** A modified-file presentation whose first block has the given rows. */
function modifiedWithRows(rows: ProposalDiffRow[]): ProposalPresentation {
  const base = reviewPresentation();
  const [file] = base.detail.files;
  if (file === undefined) throw new Error("The fixture has no file.");
  const [block] = file.blocks;
  if (block === undefined) throw new Error("The fixture has no block.");
  return {
    ...base,
    detail: { ...base.detail, files: [{ ...file, blocks: [{ ...block, rows }] }] },
    overview: {
      files: [{ relative_path: "requirements.md", kind: "Modified", added: 1, removed: 1 }],
      added: 1,
      removed: 1,
    },
  };
}

describe("the change card of a suggestion", () => {
  it("lists every file with its counts and puts the totals in the title", () => {
    const model = changeCardModel({
      ...reviewPresentation("p1", "c1", [
        { path: "requirements.md", spans: [2] },
        { path: "design.md", spans: [3] },
        { path: "tasks.md", spans: [4] },
      ]),
      overview: {
        files: [
          { relative_path: "requirements.md", kind: "Modified", added: 500, removed: 40 },
          { relative_path: "design.md", kind: "Modified", added: 170, removed: 12 },
          { relative_path: "tasks.md", kind: "Modified", added: 29, removed: 6 },
        ],
        added: 699,
        removed: 58,
      },
    });
    expect(model?.title).toBe("Changed 3 files");
    expect(model?.files.map((file) => [file.path, file.added, file.removed])).toEqual([
      ["requirements.md", 500, 40],
      ["design.md", 170, 12],
      ["tasks.md", 29, 6],
    ]);
    expect([model?.added, model?.removed]).toEqual([699, 58]);
  });

  it("names a single file in the title", () => {
    expect(changeCardModel(reviewPresentation())?.title).toBe("Changed requirements.md");
  });

  it("gives a modified file all the core's rows and never cuts them", () => {
    const many = Array.from({ length: 300 }, (_, index) => ({ ...added, after_line_number: index + 1 }));
    const model = changeCardModel(modifiedWithRows([removed, ...many]));
    expect(model?.files[0]?.rows).toHaveLength(301);
    expect(model?.files[0]?.text).toBeNull();
  });

  it("gives an added or deleted file its whole text, and a rename nothing to expand", () => {
    const presentation = wholeFilePresentation([
      wholeFile("Added", "notes.md", { text: "new\n" }),
      wholeFile("Deleted", "old.md", { text: "gone\n" }),
      wholeFile("Deleted", "before.md", { text: "same\n" }),
      wholeFile("Added", "after.md", { renamedFrom: "before.md", text: "same\n" }),
    ]);
    const model = changeCardModel(presentation);
    expect(model?.files.map((file) => [file.path, file.kind, file.text, file.rows.length])).toEqual([
      ["notes.md", "New file", { change: "Added", source: "new\n" }, 0],
      ["old.md", "Deleted file", { change: "Deleted", source: "gone\n" }, 0],
      ["after.md", "Renamed from before.md", null, 0],
    ]);
  });

  it("says in a few words why auto-accept held the change", () => {
    const base = reviewPresentation();
    expect(changeCardModel(base)?.held).toBeNull();
    expect(changeCardModel({ ...base, held: "LargeChange" })?.held).toBe("Held: large change");
    expect(changeCardModel({ ...base, held: "DeletesFile" })?.held).toBe("Held: deletes a file");
    expect(changeCardModel({ ...base, held: "DesignDocument" })?.held).toBe("Held: design document");
  });

  it("is absent without the core's overview", () => {
    expect(changeCardModel(withOverview(null))).toBeNull();
    expect(changeCardModel(reviewPresentation("p1", "c1", []))).toBeNull();
  });
});
