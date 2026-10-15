import type { ProposalDiffRow, ProposalPresentation } from "../../generated/bindings";
import { entryKindLabel, reviewEntries } from "./reviewEntries";

/** What a change card shows of a suggestion, from the core's overview (`ProposalPresentation.overview`). */
export interface ChangeCardModel {
  /** The first affected file's path. */
  file: string;
  /** The innermost heading above the first change, `null` without one. */
  section: string | null;
  /** Every heading above the first change, outermost first, for the section's tooltip. */
  sectionPath: string;
  /** Other affected files, reviewed through Open in review. */
  otherFiles: number;
  /** "New file", "Deleted file" or a rename for a whole-file change; `null` for a modified one. */
  kind: string | null;
  /** The core's bounded first rows of the first file. */
  excerpt: ProposalDiffRow[];
  /** The core's line counts over every file. */
  removed: number;
  added: number;
}

/**
 * The change card of a suggestion (SPEC-018 REQ-120): "file · section", the first lines and the
 * "+n −m" count, all from the core's overview; only the kind label and the other-file count are
 * named here from the review entries. `null` for a suggestion without files.
 */
export function changeCardModel(presentation: ProposalPresentation): ChangeCardModel | null {
  const { overview } = presentation;
  const [first, ...others] = reviewEntries(presentation.detail);
  if (overview === null || first === undefined) return null;
  return {
    file: overview.relative_path,
    section: overview.section.at(-1) ?? null,
    sectionPath: overview.section.join(" › "),
    otherFiles: others.length,
    kind: entryKindLabel(first),
    excerpt: overview.excerpt,
    removed: overview.removed,
    added: overview.added,
  };
}
