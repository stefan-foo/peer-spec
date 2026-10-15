import type { ReactElement } from "react";

import { Button, Icon, IconButton } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import { changeCardModel } from "./changeCardModel";
import { DecisionButtons } from "./DecisionButtons";
import { proposalStateLabel } from "./reviewModel";
import { ProposalDiffBlock } from "./ProposalDiff";
import type { DiscussionReview } from "./reviewStore";

/**
 * The change card of an Edit turn's outstanding proposal (SPEC-018 REQ-120): one header line
 * ("file · section", "+n −m" at the end), the first changed lines and one action row: Accept,
 * Reject, Refresh only while the core's decisions say the preview is stale, then the quiet Show in
 * document (an icon: the four labelled buttons do not fit one row of the discussion panel) and Open
 * in review. It is a front for the
 * existing review: its decisions are the review's own `DecisionButtons`, enabled only as the
 * core's decisions say; the core revalidates every decision. Without the core's `may_decide` (a
 * Viewer or Commenter of a joined specification) the card has no Accept or Reject.
 */
export function ChangeCard({
  presentation,
  review,
  busy,
  acceptUnavailable,
  onShowInDocument,
  onOpenInReview,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  /** Why the core refused to accept this suggestion earlier, or `null`. */
  acceptUnavailable: string | null;
  /** Shows the first passage in its document, or `null` when that is not possible here. */
  onShowInDocument: (() => void) | null;
  onOpenInReview: () => void;
}): ReactElement | null {
  const model = changeCardModel(presentation);
  if (model === null) return null;
  const { summary } = presentation.detail;
  const state = summary.status === "Pending" ? null : proposalStateLabel(summary);
  const more = model.otherFiles === 0 ? null : `and ${pluralize(model.otherFiles, "other file")}`;
  const links = (
    <>
      {onShowInDocument !== null && (
        <IconButton
          size="small"
          variant="borderless"
          label="Show in document"
          icon={<Icon name="document" size={14} />}
          disabled={busy}
          onClick={onShowInDocument}
        />
      )}
      <Button size="small" variant="borderless" onClick={onOpenInReview}>
        Open in review
      </Button>
    </>
  );
  return (
    <div className="change-card">
      <div className="change-card-header">
        <span className="change-card-file" title={model.file}>
          {model.file}
        </span>
        {model.section !== null && (
          <span className="change-card-section" title={model.sectionPath}>
            · {model.section}
          </span>
        )}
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
      {presentation.may_decide ? (
        <DecisionButtons
          presentation={presentation}
          review={review}
          busy={busy}
          acceptUnavailable={acceptUnavailable}
          layout="inline"
        >
          {links}
        </DecisionButtons>
      ) : (
        <div className="proposal-decisions">{links}</div>
      )}
    </div>
  );
}
