import type {
  ProposalDetail,
  ProposalFile,
  ProposalOverviewKind,
  ProposalPresentation,
} from "../../generated/bindings";

/**
 * What a suggestion changes, as the review surfaces name it (SPEC-016 REQ-107.1). The core sends
 * one `ProposalFile` per affected path with its kind; this groups them into the units a person
 * reviews: a modified file (one block per changed passage), an added file or a deleted file (one
 * whole-file block each) and a rename, whose two halves (the deleted old name and the added new
 * one, linked by `renamed_from`) are one block with both names. The core owns the blocks and their
 * identities; nothing here compares text.
 */
export type ReviewEntry =
  | { kind: "Modified"; path: string; file: ProposalFile }
  | { kind: "Added"; path: string; file: ProposalFile }
  | { kind: "Deleted"; path: string; file: ProposalFile }
  | { kind: "Renamed"; path: string; renamedFrom: string; file: ProposalFile };

/** The entries of a suggestion in the core's file order; a rename sits where its added half is. */
export function reviewEntries(detail: ProposalDetail): ReviewEntry[] {
  const renamedFrom = new Set(
    detail.files.flatMap((file) => (file.renamed_from === null ? [] : [file.renamed_from])),
  );
  return detail.files.flatMap((file): ReviewEntry[] => {
    switch (file.kind) {
      case "Modified":
        return [{ kind: "Modified", path: file.relative_path, file }];
      case "Added":
        return file.renamed_from === null
          ? [{ kind: "Added", path: file.relative_path, file }]
          : [{ kind: "Renamed", path: file.relative_path, renamedFrom: file.renamed_from, file }];
      case "Deleted":
        // The old name of a rename is shown with the new one.
        return renamedFrom.has(file.relative_path)
          ? []
          : [{ kind: "Deleted", path: file.relative_path, file }];
    }
  });
}

/** An added, deleted or renamed file: one block, accepted whole. */
export type WholeFileEntry = Exclude<ReviewEntry, { kind: "Modified" }>;

export function isWholeFile(entry: ReviewEntry): entry is WholeFileEntry {
  return entry.kind !== "Modified";
}

/** The identity of the block that accepts a whole-file entry; both halves of a rename carry it. */
export function wholeFileBlockId(entry: WholeFileEntry): string | null {
  return entry.file.blocks[0]?.id ?? null;
}

/** The words of an entry's kind (A12): "New file", "Deleted file", "Renamed from {old}". */
export function entryKindLabel(entry: ReviewEntry): string | null {
  return changeKindLabel(entry.kind === "Renamed" ? { Renamed: { from: entry.renamedFrom } } : entry.kind);
}

/** The words of a file's kind of change (A12); `null` for a modified file. */
export function changeKindLabel(kind: ProposalOverviewKind): string | null {
  if (kind === "Modified") return null;
  if (kind === "Added") return "New file";
  if (kind === "Deleted") return "Deleted file";
  return `Renamed from ${kind.Renamed.from}`;
}

/** The label of an entry in a file list: its path, with the old name of a rename. */
export function entryLabel(entry: ReviewEntry): string {
  return entry.kind === "Renamed" ? `${entry.path} (renamed from ${entry.renamedFrom})` : entry.path;
}

/**
 * The changes Accept all takes, per path: a modified file's blocks, and one for each whole-file
 * entry (a rename counts once, under its new name).
 */
export function entryChangeCounts(detail: ProposalDetail): { path: string; count: number }[] {
  return reviewEntries(detail).flatMap((entry) => {
    const count = isWholeFile(entry) ? (wholeFileBlockId(entry) === null ? 0 : 1) : entry.file.blocks.length;
    return count === 0 ? [] : [{ path: entry.path, count }];
  });
}

/** The core's added and removed lines per path (a rename under its new path); empty without an overview. */
export function overviewCounts(
  presentation: ProposalPresentation,
): ReadonlyMap<string, { added: number; removed: number }> {
  return new Map(
    (presentation.overview?.files ?? []).map((file) => [
      file.relative_path,
      { added: file.added, removed: file.removed },
    ]),
  );
}

/** One change the keyboard steps to: a modified file's block, or an added, deleted or renamed file as a whole. */
export interface ReviewChange {
  path: string;
  blockId: string;
}

/** The changes of a suggestion in review order: each file's blocks, one for a whole-file entry. */
export function reviewChanges(entries: readonly ReviewEntry[]): ReviewChange[] {
  return entries.flatMap((entry): ReviewChange[] => {
    if (!isWholeFile(entry))
      return entry.file.blocks.map((block) => ({ path: entry.path, blockId: block.id }));
    const blockId = wholeFileBlockId(entry);
    return blockId === null ? [] : [{ path: entry.path, blockId }];
  });
}
