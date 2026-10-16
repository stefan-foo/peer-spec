import type { HeldReason, ProposalDiffRow, ProposalPresentation } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { changeKindLabel, reviewEntries } from "./reviewEntries";

/** One affected file of a change card: its counts and the lines that expand below its row. */
export interface ChangeCardFile {
  path: string;
  /** "New file", "Deleted file" or a rename for a whole-file change; `null` for a modified one. */
  kind: string | null;
  added: number;
  removed: number;
  /** A modified file's changed passages as the core's rows, context included; empty for any other file. */
  rows: readonly ProposalDiffRow[];
  /** An added file's new text or a deleted file's removed text; `null` for a modified or renamed file. */
  text: { change: "Added" | "Deleted"; source: string } | null;
}

/** What a change card shows of a suggestion, from the core's overview and the retained evidence. */
export interface ChangeCardModel {
  /** "Changed requirements.md" or "Changed 3 files". */
  title: string;
  files: ChangeCardFile[];
  /** The core's line counts over every file. */
  added: number;
  removed: number;
  /** Why auto-accept left the change for review, in a few words, or `null`. */
  held: string | null;
}

const heldWording: Readonly<Record<HeldReason, string>> = {
  DeletesFile: "Held: deletes a file",
  DesignDocument: "Held: design document",
  LargeChange: "Held: large change",
};

/**
 * The change card of a suggestion (SPEC-018 REQ-120, SPEC-020 D8): every changed file with its
 * "+n −m", the totals for the title and, per file, what expands below its row. Nothing is cut: a
 * large change lists all its files and all its lines. `null` for a suggestion without files.
 */
export function changeCardModel(presentation: ProposalPresentation): ChangeCardModel | null {
  const { overview } = presentation;
  if (overview === null) return null;
  const entries = reviewEntries(presentation.detail);
  const files = overview.files.map((file): ChangeCardFile => {
    const entry = entries.find((candidate) => candidate.path === file.relative_path);
    const rows = entry?.kind === "Modified" ? entry.file.blocks.flatMap((block) => block.rows) : [];
    const text =
      entry?.kind === "Added" && entry.file.after_source !== null
        ? { change: "Added" as const, source: entry.file.after_source }
        : entry?.kind === "Deleted" && entry.file.before_source !== null
          ? { change: "Deleted" as const, source: entry.file.before_source }
          : null;
    return {
      path: file.relative_path,
      kind: changeKindLabel(file.kind),
      added: file.added,
      removed: file.removed,
      rows,
      text,
    };
  });
  const [only] = files;
  return {
    title:
      only !== undefined && files.length === 1
        ? `Changed ${only.path}`
        : `Changed ${pluralize(files.length, "file")}`,
    files,
    added: overview.added,
    removed: overview.removed,
    held: presentation.held === null ? null : heldWording[presentation.held],
  };
}
