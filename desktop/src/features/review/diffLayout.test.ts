import { describe, expect, it } from "vitest";

import type { ProposalDiffRow, ProposalFile } from "../../generated/bindings";
import { diffSegments, splitRows, unifiedRows, wordMarks } from "./diffLayout";

function row(
  kind: ProposalDiffRow["kind"],
  source: string,
  before: number | null,
  after: number | null,
): ProposalDiffRow {
  return { kind, source, before_line_number: before, after_line_number: after, line_ending: "Lf" };
}

/** A ten-line file whose line 5 changes and whose line 9 changes, each with one context line around it. */
function file(): ProposalFile {
  return {
    relative_path: "notes.md",
    kind: "Modified",
    text_diff_available: true,
    before_source: "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\n",
    after_source: "l1\nl2\nl3\nl4\nL5\nl6\nl7\nl8\nL9\nl10\n",
    after_html: null,
    before_revision: "r1",
    after_revision: "r2",
    renamed_from: null,
    blocks: [
      {
        id: "a",
        before_start: 4,
        before_end: 6,
        after_source: "",
        rows: [
          row("Context", "l4", 4, 4),
          row("Removed", "l5", 5, null),
          row("Added", "L5", null, 5),
          row("Context", "l6", 6, 6),
        ],
      },
      {
        id: "b",
        before_start: 8,
        before_end: 10,
        after_source: "",
        rows: [
          row("Context", "l8", 8, 8),
          row("Removed", "l9", 9, null),
          row("Added", "L9", null, 9),
          row("Context", "l10", 10, 10),
        ],
      },
    ],
  };
}

describe("the folds around a modified file's blocks", () => {
  it("folds the unchanged lines before, between and after the blocks", () => {
    const segments = diffSegments(file());
    expect(segments.map((segment) => segment.kind)).toEqual(["fold", "block", "fold", "block"]);
    const [before, , between] = segments;
    expect(before?.kind === "fold" && before.lines.map((line) => line.source)).toEqual(["l1", "l2", "l3"]);
    expect(
      between?.kind === "fold" && between.lines.map((line) => [line.beforeNumber, line.afterNumber]),
    ).toEqual([[7, 7]]);
  });

  it("folds what follows the last block", () => {
    const withTail = file();
    withTail.before_source = `${withTail.before_source ?? ""}l11\nl12\n`;
    const last = diffSegments(withTail).at(-1);
    expect(last?.kind === "fold" && last.lines.map((line) => line.source)).toEqual(["l11", "l12"]);
  });

  it("offsets the after number by what earlier blocks added", () => {
    const grown = file();
    const [first] = grown.blocks;
    if (first === undefined) throw new Error("The fixture has no block.");
    // The first block adds one line: everything after it moves down by one.
    first.rows = [...first.rows, row("Added", "extra", null, 7)];
    const second = grown.blocks[1];
    if (second === undefined) throw new Error("The fixture has no second block.");
    second.rows = second.rows.map((candidate) => ({
      ...candidate,
      after_line_number: candidate.after_line_number === null ? null : candidate.after_line_number + 1,
    }));
    const between = diffSegments(grown)[2];
    expect(
      between?.kind === "fold" && between.lines.map((line) => [line.beforeNumber, line.afterNumber]),
    ).toEqual([[7, 8]]);
  });

  it("shows the blocks without folds when their numbers do not agree", () => {
    const broken = file();
    const second = broken.blocks[1];
    if (second === undefined) throw new Error("The fixture has no second block.");
    second.rows = second.rows.map((candidate) => ({
      ...candidate,
      after_line_number: candidate.after_line_number === null ? null : candidate.after_line_number + 3,
    }));
    const folds = diffSegments(broken).flatMap((segment) => (segment.kind === "fold" ? [segment.key] : []));
    expect(folds).toEqual(["before-a"]);
  });
});

describe("the word marks of a changed line", () => {
  it("marks the part between what the lines share", () => {
    expect(wordMarks("the old name", "the new name")).toEqual({ removed: [4, 7], added: [4, 7] });
  });

  it("marks nothing when the lines share nothing", () => {
    expect(wordMarks("abc", "xyz")).toEqual({ removed: null, added: null });
  });

  it("marks only the inserted text of a longer line", () => {
    expect(wordMarks("a b", "a new b")).toEqual({ removed: null, added: [2, 6] });
  });
});

describe("the two layouts of a block", () => {
  const rows = [
    row("Context", "keep", 1, 1),
    row("Removed", "x1", 2, null),
    row("Removed", "x2", 3, null),
    row("Added", "y1", null, 2),
  ];

  it("keeps unified rows in order", () => {
    expect(unifiedRows(rows).map((marked) => marked.row.source)).toEqual(["keep", "x1", "x2", "y1"]);
  });

  it("puts a run's removed rows beside its added rows and leaves the missing side empty", () => {
    const split = splitRows(rows);
    expect(split.map((line) => [line.left?.row.source ?? null, line.right?.row.source ?? null])).toEqual([
      ["keep", "keep"],
      ["x1", "y1"],
      ["x2", null],
    ]);
  });
});
