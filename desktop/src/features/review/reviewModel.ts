import type {
  DecisionAvailability,
  DecisionBlocker,
  ModelChange,
  ModelChangeKind,
  ProposalDetail,
  ProposalPresentation,
  ProposalRow,
  ProposalStatus,
  ProposalSummary,
  Revertibility,
} from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import type { DisplayedProposal } from "../../ipc/review";

/**
 * Wording for the core's typed proposal presentation (`ProposalPresentationText.swift`). The core
 * decides which decisions the displayed evidence permits; this file only turns its typed answers
 * into control state and sentence-case text, and builds a decision from the evidence shown.
 */

/** The words for a proposal's review state (the native labels; "Conflict" for a conflicted one). */
export const statusLabels: Readonly<Record<ProposalStatus, string>> = {
  Pending: "Pending",
  Accepted: "Accepted",
  Rejected: "Rejected",
  Conflicted: "Conflict",
};

/** The state of a suggestion as a person reads it: "Undone" once an Undo has reverted it. */
export function proposalStateLabel(summary: Pick<ProposalSummary, "status" | "reverted_by">): string {
  return summary.reverted_by === null || summary.reverted_by === undefined
    ? statusLabels[summary.status]
    : "Undone";
}

/** Whether Undo applies: the suggestion was accepted and no accepted undo reverts it now. */
export function canOfferRevert(
  summary: Pick<ProposalSummary, "status" | "reverted_by" | "affected_paths">,
): boolean {
  // A turn change that changed only files outside the specification has nothing to undo.
  return (
    summary.status === "Accepted" &&
    (summary.reverted_by ?? null) === null &&
    summary.affected_paths.length > 0
  );
}

/** The core's reason Undo is disabled (A12), or `null` while the suggestion can be undone. */
export function revertibilityReason(revertibility: Revertibility): string | null {
  if (revertibility === "Revertible") return null;
  if (revertibility === "MissingEvidence") return "Can’t undo: the saved copy of the earlier contents is missing";
  if (revertibility === "NotApplied") return "Nothing to undo: no file was changed";
  if (revertibility === "NotAvailableHere") return "Only the host can undo";
  if (revertibility === "Unsettled")
    return "Can’t undo yet: this change is still being applied or needs recovery";
  return `Can’t undo: ${revertibility.Changed.files.join(", ")} changed after this was applied`;
}

const blockerTexts: Readonly<Record<DecisionBlocker, string>> = {
  AlreadyDecided: "This suggestion has already been accepted or rejected.",
  SourceOperationPreparing: "A source change for this suggestion is still being applied.",
  RecoveryRequired: "A source change for this suggestion needs recovery before anything else can be decided.",
  NoCurrentPreview: "No current preview is available. Refresh the suggestion to recalculate it.",
};

/** The reason the core blocked a decision, or `null` while it is available. */
export function blockerOf(availability: DecisionAvailability): DecisionBlocker | null {
  return availability === "Available" ? null : availability.Blocked.reason;
}

/** The tooltip of a decision control: what it does while available, otherwise why it cannot be used. */
export function decisionHelp(availability: DecisionAvailability, available: string): string {
  const blocker = blockerOf(availability);
  return blocker === null ? available : blockerTexts[blocker];
}

/**
 * Whether the core says this suggestion's preview is no longer current, so that Refresh is the
 * step that makes Accept possible again (the core blocks accepting with `NoCurrentPreview`).
 */
export function needsRefresh(presentation: ProposalPresentation): boolean {
  return blockerOf(presentation.decisions.accept_all) === "NoCurrentPreview";
}

/** The core refuses every decision of an accepted or rejected suggestion as already decided. */
export function isDecided(presentation: ProposalPresentation): boolean {
  return blockerOf(presentation.decisions.reject) === "AlreadyDecided";
}

/** The card's title: "Applied changes" once accepted, otherwise "Suggestion". */
export function suggestionTitle(status: ProposalStatus): string {
  return status === "Accepted" ? "Applied changes" : "Suggestion";
}

/** "1 file", "3 files". */
export function fileCount(count: number): string {
  return `${String(count)} ${count === 1 ? "file" : "files"}`;
}

/** A decision on the displayed suggestion. */
export type Decision =
  { kind: "acceptAll" } | { kind: "acceptBlock"; relativePath: string; blockId: string } | { kind: "reject" };

/** The command a decision sends, bound to the exact evidence displayed. */
export type DecisionRequest =
  | { kind: "acceptAll"; shown: DisplayedProposal; acceptanceDigest: string }
  | {
      kind: "acceptBlock";
      shown: DisplayedProposal;
      acceptanceDigest: string;
      relativePath: string;
      blockId: string;
    }
  | { kind: "reject"; shown: DisplayedProposal };

function availabilityOf(presentation: ProposalPresentation, decision: Decision): DecisionAvailability {
  switch (decision.kind) {
    case "acceptAll":
      return presentation.decisions.accept_all;
    case "acceptBlock":
      return presentation.decisions.accept_block;
    case "reject":
      return presentation.decisions.reject;
  }
}

/**
 * The command for `decision` on the displayed presentation, or `null` when the core's decisions
 * for that evidence do not allow it, or an acceptance has no reviewed preview to bind to. The
 * command still revalidates every rule; this only avoids sending what the core already refused.
 */
export function decisionRequest(
  presentation: ProposalPresentation,
  decision: Decision,
): DecisionRequest | null {
  if (blockerOf(availabilityOf(presentation, decision)) !== null) return null;
  const { summary, acceptance_digest: acceptanceDigest } = presentation.detail;
  const shown: DisplayedProposal = {
    proposal_id: summary.proposal_id,
    group_digest: summary.group_digest,
    expected_base_revision: summary.base_revision,
  };
  if (decision.kind === "reject") return { kind: "reject", shown };
  if (acceptanceDigest === null) return null;
  return decision.kind === "acceptAll"
    ? { kind: "acceptAll", shown, acceptanceDigest }
    : {
        kind: "acceptBlock",
        shown,
        acceptanceDigest,
        relativePath: decision.relativePath,
        blockId: decision.blockId,
      };
}

/**
 * Whether the retained evidence read after a failed decision shows that the decision took effect
 * anyway (the call's answer was lost, not the decision): the status it asked for, or for one block
 * more accepted blocks than were displayed.
 */
export function decisionConfirmed(
  decision: Decision,
  displayed: ProposalDetail,
  retained: ProposalDetail,
): boolean {
  switch (decision.kind) {
    case "acceptAll":
      return retained.summary.status === "Accepted";
    case "acceptBlock":
      return (
        retained.summary.status === "Accepted" ||
        retained.accepted_block_count > displayed.accepted_block_count
      );
    case "reject":
      return retained.summary.status === "Rejected";
  }
}

/** What a refused or failed decision leaves on screen. */
export interface DecisionRefusal {
  /** The error notice, or `null` when nothing failed that the person must know about. */
  failure: string | null;
  /**
   * The core's reason why it refused accepting as `unavailable` (for example a platform capability
   * the volume lacks, REQ-045.4, SCN-217); the reason is shown as the core worded it, and accepting
   * stays blocked until the suggestion is refreshed or read again after a change. `null` otherwise.
   */
  acceptUnavailable: string | null;
}

/**
 * Maps a decision the core did not confirm (`code` and `message` of its failure) and the evidence
 * read again afterwards (`null` when that read failed too) to what is shown. A decision that took
 * effect after all shows nothing; an acceptance the core refused as `unavailable` shows accepting
 * as unavailable with the core's reason; anything else is "Decision not confirmed".
 */
export function decisionRefusal(
  decision: Decision,
  code: string | undefined,
  message: string,
  displayed: ProposalDetail,
  retained: ProposalDetail | null,
): DecisionRefusal {
  if (retained !== null && decisionConfirmed(decision, displayed, retained)) {
    return { failure: null, acceptUnavailable: null };
  }
  if (decision.kind !== "reject" && code === "unavailable") {
    return { failure: null, acceptUnavailable: message };
  }
  return { failure: `Decision not confirmed: ${message}`, acceptUnavailable: null };
}

/** The history pages and the newest suggestion as one list in creation order, each once. */
export function mergedRows(pages: readonly ProposalRow[], latest: ProposalRow | null): ProposalRow[] {
  const rows = [...pages];
  if (latest !== null && !rows.some((row) => row.proposal_id === latest.proposal_id)) rows.push(latest);
  return rows.sort((a, b) => a.ordinal - b.ordinal);
}

/**
 * The source notes of a suggestion: how many blocks were accepted, a warning about affected files
 * that changed since it was made (the core's diagnostic when it gives one), and that the agent used
 * every automatic fix of the validators' problems (`fixes`, SPEC-031 D44).
 */
export function sourceNotes(detail: ProposalDetail): {
  accepted: string | null;
  warning: string | null;
  fixes: string | null;
} {
  const count = detail.accepted_block_count;
  const accepted =
    count > 0 ? `${String(count)} ${count === 1 ? "block accepted" : "blocks accepted"}` : null;
  const warning =
    detail.acceptance_diagnostic ??
    (detail.changed_paths.length > 0
      ? `Changed since this suggestion: ${detail.changed_paths.join(", ")}. The diff shows non-conflicting changes at their current lines.`
      : null);
  const attempts = detail.exhausted_fix_attempts;
  const fixes =
    attempts === null ? null : `The agent tried ${pluralize(attempts, "time")} to fix these problems.`;
  return { accepted, warning, fixes };
}

const modelChangeKinds: readonly ModelChangeKind[] = ["Added", "Changed", "Removed"];

/** One invariant or rule a suggestion changes, as its popover lists it. */
export interface ModelChangeEntry {
  key: string;
  /** "Added · Order/EntryHandler · total-not-negative", with the file when there are several. */
  label: string;
  /** The old sentence of a changed one, shown before the new one. */
  before: string | null;
  text: string;
}

/** The invariant and rule changes of a suggestion, each group with its entries (SPEC-031 D45). */
export interface ModelChangesView {
  /** One line: "Invariants: 1 added, 1 changed · Rules: 1 removed". */
  summary: string;
  groups: { group: string; entries: ModelChangeEntry[] }[];
}

/**
 * The validators' model changes of a suggestion, grouped in the order the groups first appear, or
 * `null` when there are none (the card then shows nothing).
 */
export function modelChangesView(changes: readonly ModelChange[]): ModelChangesView | null {
  if (changes.length === 0) return null;
  const severalFiles = new Set(changes.map((change) => change.path)).size > 1;
  const groups = new Map<string, ModelChange[]>();
  for (const change of changes) groups.set(change.group, [...(groups.get(change.group) ?? []), change]);
  const summary = [...groups]
    .map(([group, members]) => {
      const counts = modelChangeKinds
        .map((kind) => [kind, members.filter((member) => member.change === kind).length] as const)
        .filter(([, count]) => count > 0)
        .map(([kind, count]) => `${String(count)} ${kind.toLowerCase()}`);
      return `${group}: ${counts.join(", ")}`;
    })
    .join(" · ");
  return {
    summary,
    groups: [...groups].map(([group, members]) => ({
      group,
      entries: members.map((change, index) => ({
        key: `${change.path}|${change.element}|${change.id}|${String(index)}`,
        label: [change.change, ...(severalFiles ? [change.path] : []), change.element, change.id].join(" · "),
        before: change.change === "Changed" ? change.before : null,
        text: change.text,
      })),
    })),
  };
}

/** The exact bytes of a current file as text, or `null` when they are not UTF-8. */
export function decodeCurrentFile(bytes: readonly number[]): string | null {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(new Uint8Array(bytes));
  } catch {
    return null;
  }
}

/**
 * What the question of an Undo says about `files`, which may hold edits not from the turn. Restoring
 * one the turn `added` deletes it.
 */
export function undoQuestionText(
  files: readonly string[],
  added: ReadonlySet<string>,
): { title: string; explanation: string; keep: string; restore: string } {
  const one = files.length === 1;
  const it = one ? "it" : "them";
  const deleted = files.filter((file) => added.has(file));
  const removes = `You or another agent may have edited ${it} since. Restoring removes those edits`;
  return {
    title: one ? "Restore this file too?" : "Restore these files too?",
    explanation:
      deleted.length === 0
        ? `${removes}.`
        : one
          ? `${removes} and deletes the file, because the agent added it.`
          : `${removes} and deletes files the agent added: ${deleted.join(", ")}.`,
    keep: `Keep ${it}`,
    restore: `Restore ${it}`,
  };
}
