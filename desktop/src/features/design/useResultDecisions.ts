import { useCallback, useEffect, useState } from "react";

import type { DesignResult } from "../../generated/bindings";
import { retryDesignRequest } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { useDiscussionReview } from "../review/useDiscussionReview";

/**
 * The decisions of a shown result (SPEC-024 REQ-229.2, D35, D54, D63) through the discussion's
 * shared review, so Keep and Discard are the change card's Accept and Reject with the same checks:
 * Keep accepts the whole proposal from its current preview, or opens the full review first when the
 * proposal changes other files or a file changed since it was made; Discard rejects it; Try again
 * asks the core to discard it and start another turn on the same request.
 */
export function useResultDecisions(result: DesignResult | null, onDecided: () => void) {
  const conversationId = result?.summary.conversation_id ?? null;
  const proposalId = result?.summary.proposal_id ?? null;
  const state = useDiscussionReview(conversationId);
  const { review } = state;
  useEffect(() => {
    if (review !== null && proposalId !== null) review.want(proposalId);
  }, [review, proposalId]);
  const presentation = proposalId === null ? undefined : state.presentations.get(proposalId);
  const [retrying, setRetrying] = useState(false);
  const [retryFailure, setRetryFailure] = useState<{ proposalId: string; message: string } | null>(null);
  const [reviewOpen, setReviewOpen] = useState<string | null>(null);

  const needsReview = result !== null && (result.other_files.length > 0 || result.changed_since);
  const busy = retrying || state.deciding !== null;
  const keep = useCallback(() => {
    if (result === null || review === null) return;
    if (needsReview) {
      setReviewOpen(result.summary.proposal_id);
      return;
    }
    if (presentation === undefined) return;
    void review.decide(presentation, { kind: "acceptAll" }).then(onDecided);
  }, [result, review, needsReview, presentation, onDecided]);
  const discard = useCallback(() => {
    if (review === null || presentation === undefined) return;
    void review.decide(presentation, { kind: "reject" }).then(onDecided);
  }, [review, presentation, onDecided]);
  const tryAgain = useCallback(() => {
    if (result === null) return;
    setRetrying(true);
    setRetryFailure(null);
    retryDesignRequest(result.request_message_id).then(
      () => {
        setRetrying(false);
        onDecided();
      },
      (error: unknown) => {
        setRetrying(false);
        setRetryFailure({ proposalId: result.summary.proposal_id, message: describeFailure(error) });
        onDecided();
      },
    );
  }, [result, onDecided]);

  const decisionFailure = state.failure?.proposalId === proposalId ? state.failure.message : null;
  const failure =
    (retryFailure?.proposalId === proposalId ? retryFailure.message : null) ??
    decisionFailure ??
    (proposalId === null ? null : (state.readFailures.get(proposalId) ?? null));
  const dismissFailure = useCallback(() => {
    setRetryFailure(null);
    review?.dismissFailure();
  }, [review]);

  return {
    review,
    state,
    /** Keep and Discard wait for the current preview the decision is bound to. */
    ready: presentation !== undefined,
    busy,
    needsReview,
    keep,
    discard,
    tryAgain,
    failure,
    dismissFailure,
    /** The proposal whose full review Keep opened, until it closes. */
    reviewOpen: reviewOpen !== null && reviewOpen === proposalId ? reviewOpen : null,
    closeReview: () => {
      setReviewOpen(null);
      onDecided();
    },
  };
}
