import { type ReactElement, useState } from "react";

import { Button, InlineNotice } from "../../components";
import { FullReviewDialog } from "./FullReviewDialog";
import { SuggestionCard, type SuggestionResolution } from "./SuggestionCard";
import { useDiscussionReview } from "./useDiscussionReview";

/**
 * The suggestions of one discussion, between its transcript and its composer, in creation order
 * (`ConversationTranscript`'s proposal rows). The transcript is one content surface, so the cards
 * follow it instead of sitting between its messages (DESIGN.md 43). Each is a one-line record
 * with Show in document and Review exact source. "More suggestions" loads the history between
 * the first page and the newest suggestion; exact-source review opens one suggestion as a whole. Shows
 * nothing while the discussion has none.
 */
export function ProposalSuggestions({
  conversationId,
  presentation,
  resolution,
}: {
  conversationId: string;
  presentation: "pane" | "inline" | "page";
  resolution: SuggestionResolution | null;
}): ReactElement | null {
  const state = useDiscussionReview(conversationId);
  const { review } = state;
  const [reviewing, setReviewing] = useState<string | null>(null);
  if (review === null || (state.rows.length === 0 && state.loadFailure === null)) return null;
  return (
    <div
      className="proposal-suggestions"
      data-presentation={presentation}
      role="region"
      aria-label="Suggestions"
    >
      {state.loadFailure !== null && (
        <InlineNotice title="Couldn’t load the suggestions">{state.loadFailure}</InlineNotice>
      )}
      {state.rows.map((row) => (
        <SuggestionCard
          key={row.proposal_id}
          row={row}
          view={state}
          review={review}
          resolution={resolution}
          onFullReview={setReviewing}
        />
      ))}
      {state.hasMore && (
        <Button
          size="small"
          onClick={() => {
            review.nextPage();
          }}
        >
          More suggestions
        </Button>
      )}
      {reviewing !== null && (
        <FullReviewDialog
          proposalId={reviewing}
          view={state}
          review={review}
          onClose={() => {
            setReviewing(null);
          }}
        />
      )}
    </div>
  );
}
