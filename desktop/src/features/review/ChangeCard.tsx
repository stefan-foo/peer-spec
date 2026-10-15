import type { ReactElement } from "react";

import { Button } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { changeCardModel } from "./changeCardModel";
import { DecisionButtons } from "./DecisionButtons";
import { proposalStateLabel } from "./reviewModel";
import { ProposalDiffBlock } from "./ProposalDiff";
import type { DiscussionReview } from "./reviewStore";

/**
 * The change card of an Edit turn's outstanding proposal (SPEC-018 REQ-120): file, the first
 * changed lines, the "+n −m" count and Accept, Reject and Open in review. It is a front for the
 * existing review: its decisions are the review's own `DecisionButtons`, enabled only as the
 * core's decisions say; the core revalidates every decision. Without `canDecide` (a Viewer or Commenter) the card has no Accept or Reject.
 */
export function ChangeCard({
  presentation,
  review,
  busy,
  acceptUnavailable,
  canDecide,
  onShowInDocument,
  onOpenInReview,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  /** Why the core refused to accept this suggestion earlier, or `null`. */
  acceptUnavailable: string | null;
  canDecide: boolean;
  /** Shows the first passage in its document, or `null` when that is not possible here. */
  onShowInDocument: (() => void) | null;
  onOpenInReview: () => void;
}): ReactElement | null {
  const model = changeCardModel(presentation.detail);
  if (model === null) return null;
  const { summary } = presentation.detail;
  const state = summary.status === "Pending" ? null : proposalStateLabel(summary);
  const more = model.otherFiles === 0 ? null : `and ${pluralize(model.otherFiles, "other file")}`;
  return (
    <div className="change-card">
      <div className="change-card-header">
        <span className="change-card-file">{model.file}</span>
        {model.kind !== null && <span className="proposal-secondary">{model.kind}</span>}
        {more !== null && <span className="proposal-secondary">{more}</span>}
        {state !== null && <span className="proposal-secondary">{state}</span>}
        {(model.added > 0 || model.removed > 0) && (
          <span
            className="change-card-count"
            aria-label={`${String(model.added)} added, ${String(model.removed)} removed`}
          >
            +{model.added} −{model.removed}
          </span>
        )}
      </div>
      {model.excerpt.length > 0 && (
        <ProposalDiffBlock rows={model.excerpt} label={`Changes in ${model.file}`} />
      )}
      {canDecide && (
        <DecisionButtons
          presentation={presentation}
          review={review}
          busy={busy}
          acceptUnavailable={acceptUnavailable}
          layout="inline"
        />
      )}
      <div className="change-card-links">
        {onShowInDocument !== null && (
          <Button size="small" variant="borderless" disabled={busy} onClick={onShowInDocument}>
            Show in document
          </Button>
        )}
        <Button size="small" variant="borderless" onClick={onOpenInReview}>
          Open in review
        </Button>
      </div>
    </div>
  );
}
