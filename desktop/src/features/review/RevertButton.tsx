import { type ReactElement, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { Button, Icon } from "../../components";
import type { ProposalSummary, Revertibility } from "../../generated/bindings";
import { revertibilityReason } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";
import { UndoQuestionDialog } from "./UndoQuestionDialog";

/** What the core said about reverting the suggestion, for the state it said it in. */
type Reading =
  | { key: string; kind: "answer"; revertibility: Revertibility }
  | { key: string; kind: "failed"; message: string };

/**
 * Undo for an applied suggestion (SPEC-016 REQ-107.3): enabled while the core says every file is
 * still as the suggestion left it, otherwise disabled with the core's reason as its tooltip. The
 * core is asked when the suggestion's recorded state changes or a file of its specification
 * changes (the review's `fileGeneration`); every Undo of one suggestion shares that answer, and
 * the undo itself revalidates. It sits with the other decision controls and in the thread and
 * edit-history views.
 *
 * For a change the agent made in place (SPEC-035 D5) Undo stays enabled when the person edited a
 * file since: the core then asks Keep mine or Restore ({@link UndoQuestionDialog}).
 */
export function RevertButton({
  summary,
  review,
  busy,
  size = "small",
  label = "Undo",
}: {
  summary: Pick<
    ProposalSummary,
    "proposal_id" | "status" | "operation_status" | "reverted_by" | "applied_in_place"
  >;
  review: DiscussionReview;
  busy: boolean;
  size?: "small" | "regular";
  /** "Undo" for a card, "Undo all" for the whole change on the review page. */
  label?: string;
}): ReactElement {
  const id = summary.proposal_id;
  const fileGeneration = useSyncExternalStore(review.subscribe, () => review.getSnapshot().fileGeneration);
  const key = `${summary.status}/${summary.operation_status ?? ""}/${summary.reverted_by ?? ""}/${String(fileGeneration)}`;
  const [reading, setReading] = useState<Reading | null>(null);
  useEffect(() => {
    let current = true;
    review.revertibility(id, key).then(
      (revertibility) => {
        if (current) setReading({ key, kind: "answer", revertibility });
      },
      (error: unknown) => {
        if (current)
          setReading({
            key,
            kind: "failed",
            message: error instanceof Error ? error.message : String(error),
          });
      },
    );
    return () => {
      current = false;
    };
  }, [review, id, key]);
  const held = reading?.key === key ? reading : null;
  const reason =
    held === null
      ? "Checking whether this can be undone"
      : held.kind === "failed"
        ? held.message
        : revertibilityReason(held.revertibility);
  const inPlace = summary.applied_in_place === true;
  // In place, files edited since the turn are asked about instead of blocking Undo.
  const asks = inPlace && held?.kind === "answer" && typeof held.revertibility === "object";
  const enabled = held?.kind === "answer" && (reason === null || asks);
  const asker = useRef(Symbol("undo")).current;
  return (
    <>
      <Button
        size={size}
        disabled={busy || !enabled}
        title={asks || reason === null ? "Undo the changes this made" : reason}
        onClick={() => {
          if (inPlace) void review.undo(id, [], asker);
          else void review.revert(id);
        }}
      >
        <Icon name="revert" size={size === "small" ? 12 : 14} />
        {label}
      </Button>
      {inPlace && <UndoQuestionDialog review={review} asker={asker} />}
    </>
  );
}
