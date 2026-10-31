import type {
  HeldReason,
  ProposalDiffRow,
  ProposalFile,
  ProposalOverviewKind,
  ProposalPresentation,
} from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { changeKindLabel } from "./reviewEntries";
import { proposalStateLabel } from "./reviewModel";

/** One affected file of a change card: its counts and the file whose lines expand below its row. */
export interface ChangeCardFile {
  path: string;
  kind: ProposalOverviewKind;
  /** "New file", "Deleted file" or a rename for a whole-file change; `null` for a modified one. */
  label: string | null;
  added: number;
  removed: number;
  /** The suggestion's file the core names for this row; `null` when the evidence lacks it. */
  source: ProposalFile | null;
}

/** What expands below a file's row: a modified file's rows, or an added or deleted file's text. */
export type ChangeCardLines =
  { rows: readonly ProposalDiffRow[] } | { text: { change: "Added" | "Deleted"; source: string } };

/** What a change card shows of a suggestion, from the core's overview and the retained evidence. */
export interface ChangeCardModel {
  /** "Changed requirements.md" or "Changed 3 files". */
  title: string;
  files: ChangeCardFile[];
  /** The core's line counts over every file. */
  added: number;
  removed: number;
  /** Beside the title: why auto-accept left the change for review, or the decided state; `null` while it waits. */
  state: string | null;
  /** Whether `state` says that auto-accept held the change. */
  held: boolean;
  /** Why auto-accept held the change; `null` when it did not. */
  heldReason: HeldReason | null;
}

const heldWording: Readonly<Record<HeldReason, string>> = {
  DeletesFile: "Held: deletes a file",
  DesignDocument: "Held: design document",
  LargeChange: "Held: large change",
};

/**
 * The change card of a suggestion (SPEC-018 REQ-120, SPEC-020 D8): every changed file with its
 * "+n −m", the totals for the title and, per file, the file whose lines expand below its row (by the
 * core's index, never matched by path). Nothing is cut: a large change lists all its files and all
 * its lines. `null` for a suggestion without files.
 */
export function changeCardModel(presentation: ProposalPresentation): ChangeCardModel | null {
  const { overview, detail, held } = presentation;
  if (overview === null) return null;
  const files = overview.files.map((file): ChangeCardFile => ({
    path: file.relative_path,
    kind: file.kind,
    label: changeKindLabel(file.kind),
    added: file.added,
    removed: file.removed,
    source: detail.files[file.file_index] ?? null,
  }));
  const [only] = files;
  return {
    title:
      only !== undefined && files.length === 1
        ? `Changed ${only.path}`
        : `Changed ${pluralize(files.length, "file")}`,
    files,
    added: overview.added,
    removed: overview.removed,
    state:
      held !== null
        ? heldWording[held]
        : detail.summary.status === "Pending"
          ? null
          : proposalStateLabel(detail.summary),
    held: held !== null,
    heldReason: held,
  };
}

/**
 * The lines that expand below a file's row, built only when it is opened: every row of a modified
 * file, the whole text of an added or deleted file. `null` for a rename (its content is unchanged)
 * and for a file without lines.
 */
export function changeCardLines(file: ChangeCardFile): ChangeCardLines | null {
  const { source } = file;
  if (source === null) return null;
  if (file.kind === "Modified") {
    const rows = source.blocks.flatMap((block) => block.rows);
    return rows.length === 0 ? null : { rows };
  }
  if (file.kind === "Added" && source.after_source !== null)
    return { text: { change: "Added", source: source.after_source } };
  if (file.kind === "Deleted" && source.before_source !== null)
    return { text: { change: "Deleted", source: source.before_source } };
  return null;
}

/** Whether a file has lines to expand, without building them. */
export function hasLines(file: ChangeCardFile): boolean {
  const { source } = file;
  if (source === null) return false;
  if (file.kind === "Modified") return source.blocks.some((block) => block.rows.length > 0);
  if (file.kind === "Added") return source.after_source !== null;
  if (file.kind === "Deleted") return source.before_source !== null;
  return false;
}
