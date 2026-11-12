import { type ReactElement, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, InlineNotice } from "../../components";
import type { Message } from "../../generated/bindings";
import type { ContentSuggestions } from "../reader/ContentSurface";
import { FullReviewDialog } from "./FullReviewDialog";
import { passageId } from "./inlineReviewModel";
import { SuggestionCard, type SuggestionResolution } from "./SuggestionCard";
import { firstTranscriptSpan, transcriptSlots } from "./transcriptSlots";
import { useDiscussionReview } from "./useDiscussionReview";

/**
 * Places review records after their original messages in the shared transcript. The core owns
 * placement and decision state; React owns the measured controls over reserved renderer slots.
 * Missing-message records, load failures and history paging remain reachable in the footer.
 */
export function useTranscriptSuggestions(
  conversationId: string | null,
  messages: readonly Message[],
  presentation: "pane" | "page",
  resolution: SuggestionResolution | null,
) {
  const state = useDiscussionReview(conversationId);
  const { review } = state;
  const latestId = state.rows.at(-1)?.proposal_id;
  const [reviewing, setReviewing] = useState<{ proposalId: string; path: string | null } | null>(null);
  const openReview = useCallback((proposalId: string, path: string | null) => {
    setReviewing({ proposalId, path });
  }, []);
  const [heights, setHeights] = useState<ReadonlyMap<string, number>>(new Map());
  // The transcript's span scan depends on the messages only, not on each record change.
  const firstSpan = useMemo(() => firstTranscriptSpan(messages), [messages]);
  const placement = useMemo(
    () => transcriptSlots(messages, state.rows, (row) => row.placement_message_id, firstSpan),
    [messages, state.rows, firstSpan],
  );
  const measure = useCallback((id: string, height: number) => {
    setHeights((current) => {
      if (current.get(id) === height) return current;
      return new Map(current).set(id, height);
    });
  }, []);
  const suggestions: ContentSuggestions = {
    slots:
      review === null
        ? []
        : placement.placed.map(({ item: row, spanIndex }) => ({
            id: passageId(row.proposal_id, "transcript", "record"),
            spanIndex,
            markup: "",
            controlsHeight: heights.get(row.proposal_id) ?? 100,
            controls: (
              <MeasuredSuggestion key={row.proposal_id} id={row.proposal_id} onMeasure={measure}>
                <SuggestionCard
                  row={row}
                  latest={row.proposal_id === latestId}
                  view={state}
                  review={review}
                  resolution={resolution}
                  onFullReview={openReview}
                />
              </MeasuredSuggestion>
            ),
          })),
    reveal: null,
    onRevealed: () => undefined,
  };
  const hasFooter = state.loadFailure !== null || placement.unplaced.length > 0 || state.hasMore;
  const footer = (
    <>
      {hasFooter && review !== null && (
        <div
          className="proposal-suggestions"
          data-presentation={presentation}
          role="region"
          aria-label="Suggestions"
        >
          {state.loadFailure !== null && (
            <InlineNotice title="Couldn’t load the suggestions">{state.loadFailure}</InlineNotice>
          )}
          {placement.unplaced.map((row) => (
            <SuggestionCard
              key={row.proposal_id}
              row={row}
              latest={row.proposal_id === latestId}
              view={state}
              review={review}
              resolution={resolution}
              onFullReview={openReview}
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
        </div>
      )}
      {reviewing !== null && review !== null && (
        <FullReviewDialog
          proposalId={reviewing.proposalId}
          initialPath={reviewing.path}
          view={state}
          review={review}
          onClose={() => {
            setReviewing(null);
          }}
        />
      )}
    </>
  );
  return { messageSpans: placement.spans, suggestions, footer };
}

/** Reserves the complete card height at the current pane width, including wrapped actions and notices. */
function MeasuredSuggestion({
  id,
  onMeasure,
  children,
}: {
  id: string;
  onMeasure: (id: string, height: number) => void;
  children: ReactElement;
}) {
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const node = element.current;
    if (node === null) return;
    const measure = () => {
      onMeasure(id, Math.ceil(node.getBoundingClientRect().height));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [id, onMeasure]);
  return (
    <div ref={element} className="transcript-suggestion">
      {children}
    </div>
  );
}
