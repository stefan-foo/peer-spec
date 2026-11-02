import type { HeldReason, ProposalOverviewKind, ProposalPresentation } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { proposalStateLabel } from "./reviewModel";

/** One affected file of a change card: its counts and how it changes. */
export interface ChangeCardFile {
  path: string;
  kind: ProposalOverviewKind;
  added: number;
  removed: number;
}

/** What a change card shows of a suggestion, from the core's overview. */
export interface ChangeCardModel {
  /** "3 files changed". */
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
 * "+n −m" and the totals for the header. Nothing is cut: a large change lists all its files. The
 * lines of a file are the review page's. `null` for a suggestion without files.
 */
export function changeCardModel(presentation: ProposalPresentation): ChangeCardModel | null {
  const { overview, detail, held } = presentation;
  if (overview === null) return null;
  return {
    title: `${pluralize(overview.files.length, "file")} changed`,
    files: overview.files.map((file) => ({
      path: file.relative_path,
      kind: file.kind,
      added: file.added,
      removed: file.removed,
    })),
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
