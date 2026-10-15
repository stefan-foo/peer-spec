import type { ProposalDetail, ProposalDiffRow } from "../../generated/bindings";
import { entryKindLabel, reviewEntries } from "./reviewEntries";

/** A change card shows at most this many changed lines (REQ-120.4, design §9); larger changes are reviewed in full. */
export const changeCardExcerptLimit = 6;

/** What a change card shows of a suggestion, from the core's preview rows alone. */
export interface ChangeCardModel {
  /** The first affected file's path. */
  file: string;
  /** Other affected files, reviewed through Open in review. */
  otherFiles: number;
  /** "New file", "Deleted file" or a rename, for a file without line rows; `null` for a modified one. */
  kind: string | null;
  /** The first changed rows of the first file, removed and added only, at most {@link changeCardExcerptLimit}. */
  excerpt: ProposalDiffRow[];
  /** Removed and added rows of every file's preview blocks. */
  removed: number;
  added: number;
}

function changedRows(rows: readonly ProposalDiffRow[]): ProposalDiffRow[] {
  return rows.filter((row) => row.kind === "Removed" || row.kind === "Added");
}

/**
 * The change card of a suggestion (SPEC-018 REQ-120): its first file, that file's first changed
 * lines and the "+n −m" count. The core computes the rows (`ProposalBlock.rows`); this only picks
 * and trims them for display. `null` for a suggestion without files.
 */
export function changeCardModel(detail: ProposalDetail): ChangeCardModel | null {
  const entries = reviewEntries(detail);
  const [first, ...others] = entries;
  if (first === undefined) return null;
  const all = entries.flatMap((entry) => changedRows(entry.file.blocks.flatMap((b) => b.rows)));
  return {
    file: first.path,
    otherFiles: others.length,
    kind: entryKindLabel(first),
    excerpt: changedRows(first.file.blocks.flatMap((block) => block.rows)).slice(0, changeCardExcerptLimit),
    removed: all.filter((row) => row.kind === "Removed").length,
    added: all.filter((row) => row.kind === "Added").length,
  };
}
