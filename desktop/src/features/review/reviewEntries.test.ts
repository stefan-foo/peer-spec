import { describe, expect, it } from "vitest";

import {
  orderedPassages,
  unplacedSuggestions,
  wholeFileSteps,
  adjacentPassage,
  changeCounts,
  inlineDecision,
  suggestionRecord,
} from "./inlineReviewModel";
import {
  createdPaths,
  entryChangeCounts,
  entryKindLabel,
  entryLabel,
  isWholeFile,
  reviewEntries,
  wholeFileBlockId,
} from "./reviewEntries";
import {
  noRevert,
  reviewDocuments,
  reviewPresentation,
  wholeFile,
  wholeFilePresentation,
} from "./reviewFixtures";
import { acceptAllLabel } from "./reviewModel";
import { ReviewStore } from "./reviewStore";
import { EntityCache } from "../../app/entityCache";
import type { OutstandingSuggestion } from "./specificationReview";

function suggestion(presentation = wholeFilePresentation([])): OutstandingSuggestion {
  return {
    presentation,
    review: new ReviewStore(new EntityCache(), {
      ...noRevert,
      list: () => Promise.resolve([]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      decide: () => Promise.resolve(presentation.detail),
    }).of("c1"),
  };
}

const added = wholeFile("Added", "adrs/001.md", { blockId: "block-added" });
const deleted = wholeFile("Deleted", "old.md", { blockId: "block-deleted" });
// Both halves of a rename carry the same block, as the core sends them.
const renameOld = wholeFile("Deleted", "notes.md", { blockId: "block-rename" });
const renameNew = wholeFile("Added", "guide.md", { blockId: "block-rename", renamedFrom: "notes.md" });

describe("review entries", () => {
  it("name an added file, a deleted file and a modified file by their kind", () => {
    const detail = wholeFilePresentation([...reviewPresentation().detail.files, added, deleted]).detail;
    const entries = reviewEntries(detail);
    expect(entries.map((entry) => [entry.kind, entry.path])).toEqual([
      ["Modified", "requirements.md"],
      ["Added", "adrs/001.md"],
      ["Deleted", "old.md"],
    ]);
    expect(entries.map(entryKindLabel)).toEqual([null, "New file", "Deleted file"]);
    expect(entries.filter(isWholeFile).map(wholeFileBlockId)).toEqual(["block-added", "block-deleted"]);
  });

  it("show a rename as one block with both names", () => {
    const detail = wholeFilePresentation([renameOld, renameNew]).detail;
    const entries = reviewEntries(detail);
    expect(entries).toHaveLength(1);
    const [rename] = entries;
    expect(rename).toMatchObject({ kind: "Renamed", path: "guide.md", renamedFrom: "notes.md" });
    expect(rename && entryKindLabel(rename)).toBe("Renamed from notes.md");
    expect(rename && entryLabel(rename)).toBe("guide.md (renamed from notes.md)");
  });

  it("count a whole file or a rename as one change", () => {
    const detail = wholeFilePresentation([added, deleted, renameOld, renameNew]).detail;
    expect(entryChangeCounts(detail)).toEqual([
      { path: "adrs/001.md", count: 1 },
      { path: "old.md", count: 1 },
      { path: "guide.md", count: 1 },
    ]);
    expect(acceptAllLabel(detail)).toBe("Accept all 3 changes in 3 files");
    expect(suggestionRecord(detail)).toBe("Suggested 3 changes in 3 files");
  });

  it("name the documents accepting creates, for one block or for all", () => {
    const detail = wholeFilePresentation([added, deleted, renameOld, renameNew]).detail;
    expect(createdPaths(detail, null)).toEqual(["adrs/001.md", "guide.md"]);
    expect(createdPaths(detail, "block-rename")).toEqual(["guide.md"]);
    expect(createdPaths(detail, "block-deleted")).toEqual([]);
  });
});

describe("whole-file review steps", () => {
  const presentation = wholeFilePresentation([added, deleted, renameOld, renameNew]);
  const outstanding = suggestion(presentation);

  it("are steps of the review keys, in path order, beside the placed passages", () => {
    const steps = wholeFileSteps([outstanding]);
    expect(steps.map((step) => [step.path, step.entry.kind])).toEqual([
      ["adrs/001.md", "Added"],
      ["guide.md", "Renamed"],
      ["old.md", "Deleted"],
    ]);
    expect(adjacentPassage(steps, steps[0]?.id ?? null, "requirements.md", 1)?.path).toBe("guide.md");
    expect(adjacentPassage(steps, steps[2]?.id ?? null, "requirements.md", 1)).toBeNull();
  });

  it("are not passages and are not reported as suggestions that cannot be shown in place", () => {
    expect(orderedPassages([outstanding], reviewDocuments)).toEqual([]);
    expect(unplacedSuggestions([outstanding], "requirements.md", "r1", new Set())).toEqual([]);
    expect(changeCounts([outstanding], reviewDocuments).map((entry) => entry.count)).toEqual([1, 1, 1]);
  });

  it("are decided by the block of their entry, a rename under its new name", () => {
    const [rename] = wholeFileSteps([outstanding]).filter((step) => step.entry.kind === "Renamed");
    if (rename === undefined) throw new Error("The rename is not a step.");
    expect(inlineDecision(rename, "accept")).toEqual({
      kind: "acceptBlock",
      relativePath: "guide.md",
      blockId: "block-rename",
    });
    // Reject stays whole-suggestion.
    expect(inlineDecision(rename, "reject")).toEqual({ kind: "reject" });
  });
});
