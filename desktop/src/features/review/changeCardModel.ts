import type {
  HeldReason,
  OutsideChange,
  ProposalOverviewKind,
  ProposalPresentation,
} from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { proposalStateLabel } from "./reviewModel";

/**
 * One affected file of a change card: its counts and how it changes. A file `outside` the
 * specification (SPEC-035 D5) has no lines to count, no review of its own and no Undo.
 */
export interface ChangeCardFile {
  path: string;
  kind: ProposalOverviewKind;
  added: number;
  removed: number;
  outside: boolean;
}

/** How a file outside the specification changed, as the card's mark for an added, deleted or modified file. */
export function outsideKind(change: OutsideChange): ProposalOverviewKind {
  return change;
}

/** What a change card shows of a suggestion, from the core's overview. */
export interface ChangeCardModel {
  /** "3 files changed", the files outside the specification included. */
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
 * The change card of a suggestion (SPEC-018 REQ-120, SPEC-035 D8): every changed file with its
 * "+n −m" and the totals for the header. Nothing is cut: a large change lists all its files, then
 * the files an in-place turn changed outside the specification. The lines of a file are the review
 * page's. `null` for a suggestion without files.
 */
export function changeCardModel(presentation: ProposalPresentation): ChangeCardModel | null {
  const { overview, detail, held } = presentation;
  const outside = presentation.outside_files;
  if (overview === null && outside.length === 0) return null;
  const specificationFiles = overview?.files ?? [];
  return {
    title: `${pluralize(specificationFiles.length + outside.length, "file")} changed`,
    files: [
      ...specificationFiles.map((file) => ({
        path: file.relative_path,
        kind: file.kind,
        added: file.added,
        removed: file.removed,
        outside: false,
      })),
      ...outside.map((file) => ({
        path: file.relative_path,
        kind: outsideKind(file.change),
        added: 0,
        removed: 0,
        outside: true,
      })),
    ],
    added: overview?.added ?? 0,
    removed: overview?.removed ?? 0,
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
