import type { ReactElement } from "react";

import { Button, type ControlSize, InlineNotice, LoadingStatus } from "../../components";
import type { DiscussionReview } from "./reviewStore";

/**
 * What a suggestion shows while the core's presentation of it is not held: a loading status, or
 * the reason it could not be read with Try again, which asks the core for a fresh read. Try again
 * waits while a decision is in flight.
 */
export function SuggestionUnavailable({
  proposalId,
  review,
  readFailure,
  busy,
  size,
}: {
  proposalId: string;
  review: DiscussionReview;
  /** Why the read failed; `null` while it is still running. */
  readFailure: string | null;
  busy: boolean;
  size: ControlSize;
}): ReactElement {
  if (readFailure === null) return <LoadingStatus bar>Loading suggestion…</LoadingStatus>;
  return (
    <>
      <InlineNotice>{readFailure}</InlineNotice>
      <div className="proposal-decisions">
        <Button
          size={size}
          disabled={busy}
          onClick={() => {
            void review.refreshPresentation(proposalId);
          }}
        >
          Try again
        </Button>
      </div>
    </>
  );
}

/** A decision's or refresh's failure for the suggestion, until the person dismisses it. */
export function SuggestionFailure({
  message,
  review,
}: {
  message: string;
  review: DiscussionReview;
}): ReactElement {
  return (
    <InlineNotice
      onDismiss={() => {
        review.dismissFailure();
      }}
    >
      {message}
    </InlineNotice>
  );
}
