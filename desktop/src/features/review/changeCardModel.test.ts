import { describe, expect, it } from "vitest";

import type { ProposalOverview, ProposalPresentation } from "../../generated/bindings";
import { changeCardModel } from "./changeCardModel";
import { reviewPresentation, wholeFile, wholeFilePresentation } from "./reviewFixtures";

function withOverview(overview: ProposalOverview | null): ProposalPresentation {
  return { ...reviewPresentation(), overview };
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
          { relative_path: "requirements.md", file_index: 0, kind: "Modified", added: 500, removed: 40 },
          { relative_path: "design.md", file_index: 1, kind: "Modified", added: 170, removed: 12 },
          { relative_path: "tasks.md", file_index: 2, kind: "Modified", added: 29, removed: 6 },
        ],
        added: 699,
        removed: 58,
      },
    });
    expect(model?.title).toBe("3 files changed");
    expect(model?.files.map((file) => [file.path, file.added, file.removed])).toEqual([
      ["requirements.md", 500, 40],
      ["design.md", 170, 12],
      ["tasks.md", 29, 6],
    ]);
    expect([model?.added, model?.removed]).toEqual([699, 58]);
  });

  it("counts a single file in the title", () => {
    expect(changeCardModel(reviewPresentation())?.title).toBe("1 file changed");
  });

  it("lists an added, deleted and renamed file by how it changes, a rename once under its new name", () => {
    const presentation = wholeFilePresentation([
      wholeFile("Added", "notes.md", { text: "new\n" }),
      wholeFile("Deleted", "old.md", { text: "gone\n" }),
      wholeFile("Deleted", "before.md", { text: "same\n" }),
      wholeFile("Added", "after.md", { renamedFrom: "before.md", text: "same\n" }),
    ]);
    expect(changeCardModel(presentation)?.files.map((file) => [file.path, file.kind])).toEqual([
      ["notes.md", "Added"],
      ["old.md", "Deleted"],
      ["after.md", { Renamed: { from: "before.md" } }],
    ]);
  });

  it("lists the files changed outside the specification after the others and counts them in the title", () => {
    const model = changeCardModel({
      ...reviewPresentation(),
      outside_files: [
        { relative_path: "src/main.rs", change: "Modified" },
        { relative_path: "notes/new.md", change: "Added" },
        { relative_path: "old.txt", change: "Deleted" },
      ],
    });
    expect(model?.title).toBe("4 files changed");
    expect(
      model?.files.map((file) => [file.path, file.kind, file.outside, file.added, file.removed]),
    ).toEqual([
      ["requirements.md", "Modified", false, 1, 1],
      ["src/main.rs", "Modified", true, 0, 0],
      ["notes/new.md", "Added", true, 0, 0],
      ["old.txt", "Deleted", true, 0, 0],
    ]);
    expect([model?.added, model?.removed]).toEqual([1, 1]);
  });

  it("shows a card for a turn that changed only files outside the specification", () => {
    const model = changeCardModel({
      ...withOverview(null),
      outside_files: [{ relative_path: "src/main.rs", change: "Modified" }],
    });
    expect(model?.title).toBe("1 file changed");
    expect(model?.files.map((file) => [file.path, file.outside])).toEqual([["src/main.rs", true]]);
    expect([model?.added, model?.removed]).toEqual([0, 0]);
  });

  it("says in a few words why auto-accept held the change", () => {
    const base = reviewPresentation();
    expect(changeCardModel(base)?.state).toBeNull();
    expect(changeCardModel({ ...base, held: "LargeChange" })?.state).toBe("Held: large change");
    expect(changeCardModel({ ...base, held: "DeletesFile" })?.state).toBe("Held: deletes a file");
    expect(changeCardModel({ ...base, held: "DesignDocument" })?.state).toBe("Held: design document");
    expect(changeCardModel({ ...base, held: "DesignDocument" })?.held).toBe(true);
  });

  it("is absent without the core's overview", () => {
    expect(changeCardModel(withOverview(null))).toBeNull();
    expect(changeCardModel(reviewPresentation("p1", "c1", []))).toBeNull();
  });
});
