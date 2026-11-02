import { type ReactElement, useEffect, useState, useSyncExternalStore } from "react";

import { Button, Icon } from "../../components";
import type { ProposalSummary, Revertibility } from "../../generated/bindings";
import { revertibilityReason } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";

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
 */
export function RevertButton({
  summary,
  review,
  busy,
  size = "small",
  label = "Undo",
}: {
  summary: Pick<ProposalSummary, "proposal_id" | "status" | "operation_status" | "reverted_by">;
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
  const enabled = held?.kind === "answer" && reason === null;
  return (
    <Button
      size={size}
      disabled={busy || !enabled}
      title={reason ?? "Undo the changes this suggestion made"}
      onClick={() => {
        void review.revert(id);
      }}
    >
      <Icon name="revert" size={size === "small" ? 12 : 14} />
      {label}
    </Button>
  );
}
