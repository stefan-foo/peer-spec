import { type ReactElement, useEffect, useMemo, useRef, useState } from "react";

import { Button, InlineNotice } from "../../components";
import type { ProposalDetail, ProposalRow } from "../../generated/bindings";
import { ChangeCard } from "./ChangeCard";
import { changeCardModel } from "./changeCardModel";
import { suggestionRecord } from "./inlineReviewModel";
import { useReviewNavigation } from "./ReviewNavigation";
import {
  canOfferRevert,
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
      {notes.fixes !== null && <InlineNotice severity="warning">{notes.fixes}</InlineNotice>}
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
 * An outstanding or accepted suggestion is a change card (SPEC-018 REQ-120, SPEC-035 D8): its
 * changed files with their counts, and Accept, Reject and Review (Undo once accepted). A card that needs a decision never folds; an accepted one folds to one line once a
 * person has written after it, and a click unfolds it again. A rejected suggestion stays a one-line
 * record. Review happens in the review dialog. Whether the person may decide comes from the core
 * (`ProposalPresentation.may_decide`).
 */
export function SuggestionCard({
  row,
  latest,
  view,
  review,
  onFullReview,
}: {
  row: ProposalRow;
  /** Only the latest accepted card loads its full evidence automatically. */
  latest: boolean;
  view: ReviewView;
  review: DiscussionReview;
  resolution: SuggestionResolution | null;
  /** Opens the review of the suggestion, on `path` when a file was chosen. */
  onFullReview: (proposalId: string, path: string | null) => void;
}): ReactElement {
  const id = row.proposal_id;
  const presentation = view.presentations.get(id);
  const navigation = useReviewNavigation();
  const record = useRef<HTMLElement>(null);
  // The user's own fold or unfold wins over the core's default.
  const [foldedByUser, setFoldedByUser] = useState<boolean | null>(null);
  const accepted = row.status === "Accepted";
  const wantsDetails = row.is_outstanding || (accepted && (latest || foldedByUser === false));
  useEffect(() => {
    if (wantsDetails) review.want(id);
  }, [review, id, wantsDetails]);
  const request = navigation?.discussion;
  useEffect(() => {
    if (request?.proposalId === id && request.conversationId === row.conversation_id) {
      record.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
      record.current?.focus({ preventScroll: true });
    }
  }, [request, id, row.conversation_id]);
  const failure = view.failure?.proposalId === id ? view.failure.message : null;
  const showCard = row.is_outstanding || (accepted && (latest || foldedByUser !== null));
  const model = useMemo(
    () => (showCard && presentation?.transcript.shows_card === true ? changeCardModel(presentation) : null),
    [presentation, showCard],
  );
  const folded = foldedByUser ?? presentation?.transcript.starts_collapsed === true;
  // Only an applied change folds; a card that waits for a decision stays open.
  const fold =
    presentation?.detail.summary.status === "Accepted"
      ? {
          folded,
          onToggle: () => {
            setFoldedByUser(!folded);
          },
        }
      : null;
  return (
    <section
      ref={record}
      tabIndex={-1}
      className="proposal-card"
      aria-label={`${suggestionTitle(row.status)}, ${statusLabels[row.status]}`}
    >
      {presentation !== undefined && model !== null ? (
        <ChangeCard
          model={model}
          presentation={presentation}
          review={review}
          busy={view.deciding !== null}
          acceptUnavailable={view.acceptUnavailable.get(id) ?? null}
          onOpenInReview={(path) => {
            onFullReview(id, path);
          }}
          fold={fold}
        />
      ) : (
        <div className="proposal-record">
          <span className="proposal-record-text">
            {presentation === undefined ? suggestionTitle(row.status) : suggestionRecord(presentation.detail)}
          </span>
          <span className="proposal-secondary">{proposalStateLabel(row)}</span>
          <Button
            variant="borderless"
            onClick={() => {
              onFullReview(id, null);
            }}
          >
            Review exact source
          </Button>
          {accepted && !latest && foldedByUser !== false && (
            <Button
              variant="borderless"
              aria-expanded={false}
              onClick={(event) => {
                if (document.activeElement === event.currentTarget) record.current?.focus({ preventScroll: true });
                setFoldedByUser(false);
              }}
            >
              Show changes
            </Button>
          )}
          {wantsDetails && presentation !== undefined && canOfferRevert(row) && (
            <RevertButton summary={row} review={review} busy={view.deciding !== null} />
          )}
        </div>
      )}
      {presentation?.may_contain_rejected != null && (
        <p className="proposal-caption">May still contain changes from the rejected suggestion</p>
      )}
      {wantsDetails && presentation === undefined && (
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
