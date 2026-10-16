import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { ProposalDetail, ProposalPresentation, ProposalRow } from "../../generated/bindings";
import { ChangeCard } from "./ChangeCard";
import { changeCardModel } from "./changeCardModel";
import { suggestionRecord } from "./inlineReviewModel";
import { useReviewNavigation } from "./ReviewNavigation";
import {
  canOfferRevert,
  isDecided,
  proposalStateLabel,
  sourceNotes,
  statusLabels,
  suggestionTitle,
} from "./reviewModel";
import { RevertButton } from "./RevertButton";
import type { DiscussionReview, ReviewView } from "./reviewStore";
import { SuggestionFailure, SuggestionUnavailable } from "./SuggestionStatus";

/** Discussion resolution remains independent of source decisions. */
export interface SuggestionResolution {
  resolved: boolean;
  busy: boolean;
  onToggle: () => void;
}

/** Core source notes and refusals, shared by exact-source review and the thread record. */
export function SuggestionNotices({
  detail,
  diagnostic,
  acceptUnavailable,
  mayContainRejected,
}: {
  detail: ProposalDetail;
  diagnostic: string | null;
  acceptUnavailable: string | null;
  /** The turn started from changes of a suggestion that was rejected meanwhile. */
  mayContainRejected: boolean;
}): ReactElement {
  const notes = sourceNotes(detail);
  return (
    <>
      {mayContainRejected && (
        <InlineNotice severity="warning">May still contain changes from the rejected suggestion</InlineNotice>
      )}
      {notes.accepted !== null && <p className="proposal-caption">{notes.accepted}</p>}
      {notes.warning !== null && <InlineNotice severity="warning">{notes.warning}</InlineNotice>}
      {diagnostic !== null && <InlineNotice severity="warning">{diagnostic}</InlineNotice>}
      {acceptUnavailable !== null && (
        <InlineNotice severity="warning" title="Accepting was refused">
          {acceptUnavailable}
        </InlineNotice>
      )}
    </>
  );
}

/**
 * An outstanding or accepted suggestion is a change card (SPEC-018 REQ-120, SPEC-020 D8): every
 * changed file with its counts, expandable, and Accept, Reject and Open in review (Revert once
 * accepted). A card that needs a decision never folds; an accepted one folds to one line once a
 * person has written after it, and a click unfolds it again. A rejected suggestion stays a one-line
 * record. Review happens in the review dialog. Whether the person may decide comes from the core
 * (`ProposalPresentation.may_decide`).
 */
export function SuggestionCard({
  row,
  view,
  review,
  onFullReview,
}: {
  row: ProposalRow;
  view: ReviewView;
  review: DiscussionReview;
  resolution: SuggestionResolution | null;
  onFullReview: (proposalId: string) => void;
}): ReactElement {
  const id = row.proposal_id;
  const presentation = view.presentations.get(id);
  const navigation = useReviewNavigation();
  const record = useRef<HTMLElement>(null);
  useEffect(() => {
    review.want(id);
  }, [review, id]);
  const request = navigation?.discussion;
  useEffect(() => {
    if (request?.proposalId === id && request.conversationId === row.conversation_id) {
      record.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
      record.current?.focus({ preventScroll: true });
    }
  }, [request, id, row.conversation_id]);
  const failure = view.failure?.proposalId === id ? view.failure.message : null;
  // The user's own fold or unfold wins over the default: folded once the chat has moved on.
  const [unfoldedByUser, setUnfoldedByUser] = useState<boolean | null>(null);
  const applied = presentation?.detail.summary.status === "Accepted";
  const showsCard =
    presentation !== undefined &&
    changeCardModel(presentation) !== null &&
    (applied || !isDecided(presentation));
  const unfolded = unfoldedByUser ?? presentation?.transcript.has_following_person_message !== true;
  return (
    <section
      ref={record}
      tabIndex={-1}
      className="proposal-card"
      aria-label={`${suggestionTitle(row.status)}, ${statusLabels[row.status]}`}
    >
      {presentation !== undefined && showsCard ? (
        applied && !unfolded ? (
          <FoldedChange
            presentation={presentation}
            onUnfold={() => {
              setUnfoldedByUser(true);
            }}
          />
        ) : (
          <ChangeCard
            presentation={presentation}
            review={review}
            busy={view.deciding !== null}
            acceptUnavailable={view.acceptUnavailable.get(id) ?? null}
            onOpenInReview={() => {
              onFullReview(id);
            }}
            onCollapse={
              applied
                ? () => {
                    setUnfoldedByUser(false);
                  }
                : null
            }
          />
        )
      ) : (
        <div className="proposal-record">
          <span className="proposal-record-text">
            {presentation === undefined ? suggestionTitle(row.status) : suggestionRecord(presentation.detail)}
          </span>
          <span className="proposal-secondary">{proposalStateLabel(row)}</span>
          <Button
            variant="borderless"
            onClick={() => {
              onFullReview(id);
            }}
          >
            Review exact source
          </Button>
          {canOfferRevert(row) && (
            <RevertButton summary={row} review={review} busy={view.deciding !== null} />
          )}
        </div>
      )}
      {presentation?.may_contain_rejected != null && (
        <p className="proposal-caption">May still contain changes from the rejected suggestion</p>
      )}
      {presentation === undefined && (
        <SuggestionUnavailable
          proposalId={id}
          review={review}
          readFailure={view.readFailures.get(id) ?? null}
          busy={view.deciding !== null}
          size="small"
        />
      )}
      {view.acceptUnavailable.has(id) && (
        <InlineNotice title="Accepting is unavailable" severity="warning">
          {view.acceptUnavailable.get(id)}
        </InlineNotice>
      )}
      {row.diagnostic !== null && <InlineNotice severity="warning">{row.diagnostic}</InlineNotice>}
      {failure !== null && <SuggestionFailure message={failure} review={review} />}
    </section>
  );
}

/**
 * An applied change after the chat moved on (SPEC-020 D8): one line with its title, counts and
 * state; a click shows the card again. Only an applied change folds: a card that waits for a
 * decision stays open.
 */
function FoldedChange({
  presentation,
  onUnfold,
}: {
  presentation: ProposalPresentation;
  onUnfold: () => void;
}): ReactElement | null {
  const model = changeCardModel(presentation);
  if (model === null) return null;
  return (
    <button
      type="button"
      className="change-card-header change-card-folded"
      aria-expanded="false"
      onClick={onUnfold}
    >
      <Icon name="disclosure" size={12} />
      <span className="change-card-title">{model.title}</span>
      <span className="proposal-secondary">{proposalStateLabel(presentation.detail.summary)}</span>
      {(model.added > 0 || model.removed > 0) && (
        <span className="change-card-count">
          +{model.added} −{model.removed}
        </span>
      )}
    </button>
  );
}
