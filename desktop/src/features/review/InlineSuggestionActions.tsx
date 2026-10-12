import { Button } from "../../components";
import { inlineDecision, type ReviewPassage } from "./inlineReviewModel";
import { type Decision, decisionHelp } from "./reviewModel";

/** Controls occupy a renderer-reserved slot; evidence is the passage's complete displayed presentation. */
export function InlineSuggestionActions({
  entry,
  title,
  busy,
  onDecide,
  onDiscussion,
}: {
  entry: ReviewPassage;
  title: string;
  busy: boolean;
  onDecide: (entry: ReviewPassage, decision: Decision) => void;
  onDiscussion: (entry: ReviewPassage) => void;
}) {
  const { presentation, review, passage } = entry;
  const { decisions } = presentation;
  const accept = inlineDecision(entry, "accept");
  const reject = inlineDecision(entry, "reject");
  const block = decisions.accept_block === "Available";
  const availability = block ? decisions.accept_block : decisions.accept_all;
  const scope = `${title}, block ${String(passage.span_index + 1)}`;
  const unavailable = review.getSnapshot().acceptUnavailable.get(presentation.detail.summary.proposal_id);
  return (
    <div className="reader-suggestion-actions" role="group" aria-label={`Suggested change in ${scope}`}>
      <span className="reader-suggestion-origin">Agent · suggested change</span>
      <Button
        variant="borderless"
        aria-label={`Open proposing discussion for change in ${scope}`}
        onClick={() => {
          onDiscussion(entry);
        }}
      >
        In discussion
      </Button>
      <Button
        variant="borderless"
        aria-label={`Reject suggestion containing change in ${scope}`}
        title={decisionHelp(
          decisions.reject,
          "Reject this entire suggestion across all files; accepted blocks stay",
        )}
        disabled={busy || reject === null}
        onClick={() => {
          if (reject !== null) onDecide(entry, reject);
        }}
      >
        Reject
      </Button>
      <Button
        aria-label={block ? `Accept change in ${scope}` : `Accept suggestion in ${title}`}
        title={
          unavailable ??
          decisionHelp(
            availability,
            block ? "Accept only this changed block" : "Accept this entire suggestion across all files",
          )
        }
        disabled={busy || accept === null}
        onClick={() => {
          if (accept !== null) onDecide(entry, accept);
        }}
      >
        Accept
      </Button>
    </div>
  );
}
