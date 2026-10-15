import { type ReactElement, useEffect, useRef } from "react";

import { Button, InlineNotice } from "../../components";
import type { ProposalDetail, ProposalRow } from "../../generated/bindings";
import { ChangeCard } from "./ChangeCard";
import { passageId, suggestionRecord } from "./inlineReviewModel";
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
 * An outstanding suggestion is a change card (SPEC-018 REQ-120): file, first changed lines and
 * Accept, Reject and Open in review. A decided one stays a one-line publication record. Review
 * happens in the document or the retained exact-source dialog. `canDecide` is false for a Viewer or
 * Commenter, whose card has no Accept or Reject.
 */
export function SuggestionCard({
  row,
  view,
  review,
  canDecide,
  onFullReview,
}: {
  row: ProposalRow;
  view: ReviewView;
  review: DiscussionReview;
  resolution: SuggestionResolution | null;
  canDecide: boolean;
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
  const firstFile = presentation?.files.find(
    (file) => "Placed" in file.placement && file.placement.Placed.passages.length > 0,
  );
  const firstPassage =
    firstFile !== undefined && "Placed" in firstFile.placement
      ? firstFile.placement.Placed.passages[0]
      : undefined;
  const showInDocument =
    navigation?.canOpenDocument === true && firstFile !== undefined && firstPassage !== undefined
      ? () => {
          navigation.show(
            row.specification_id,
            firstFile.relative_path,
            passageId(id, firstFile.relative_path, firstPassage.block_id),
          );
        }
      : null;
  const failure = view.failure?.proposalId === id ? view.failure.message : null;
  return (
    <section
      ref={record}
      tabIndex={-1}
      className="proposal-card"
      aria-label={`${suggestionTitle(row.status)}, ${statusLabels[row.status]}`}
    >
      {presentation !== undefined && !isDecided(presentation) ? (
        <ChangeCard
          presentation={presentation}
          review={review}
          busy={view.deciding !== null}
          acceptUnavailable={view.acceptUnavailable.get(id) ?? null}
          canDecide={canDecide}
          onShowInDocument={showInDocument}
          onOpenInReview={() => {
            onFullReview(id);
          }}
        />
      ) : (
        <div className="proposal-record">
          <span className="proposal-record-text">
            {presentation === undefined ? suggestionTitle(row.status) : suggestionRecord(presentation.detail)}
          </span>
          <span className="proposal-secondary">{proposalStateLabel(row)}</span>
          {showInDocument !== null && (
            <Button variant="borderless" disabled={view.deciding !== null} onClick={showInDocument}>
              Show in document
            </Button>
          )}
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
