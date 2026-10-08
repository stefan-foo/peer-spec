import { Button } from "../../components";
import { type ReviewPassage } from "./inlineReviewModel";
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
  const { presentation, review, passage, path } = entry;
  const { decisions } = presentation;
  const view = review.getSnapshot();
  const block = decisions.accept_block === "Available";
  const availability = block ? decisions.accept_block : decisions.accept_all;
  const scope = `${title}, block ${String(passage.span_index + 1)}`;
  const unavailable = view.acceptUnavailable.get(presentation.detail.summary.proposal_id);
  return (
    <div className="reader-suggestion-actions" role="group" aria-label={`Suggested change in ${scope}`}>
      <Button
        variant="prominent"
        aria-label={block ? `Accept change in ${scope}` : `Accept suggestion in ${title}`}
        title={
          unavailable ??
          decisionHelp(
            availability,
            block ? "Accept only this changed block" : "Accept this entire suggestion across all files",
          )
        }
        disabled={
          busy ||
          view.deciding !== null ||
          availability !== "Available" ||
          unavailable !== undefined ||
          presentation.detail.acceptance_digest === null
        }
        onClick={() => {
          onDecide(
            entry,
            block
              ? { kind: "acceptBlock", relativePath: path, blockId: passage.block_id }
              : { kind: "acceptAll" },
          );
        }}
      >
        Accept
      </Button>
      <Button
        aria-label={`Reject suggestion containing change in ${scope}`}
        title={decisionHelp(
          decisions.reject,
          "Reject this entire suggestion across all files; accepted blocks stay",
        )}
        disabled={busy || view.deciding !== null || decisions.reject !== "Available"}
        onClick={() => {
          onDecide(entry, { kind: "reject" });
        }}
      >
        Reject
      </Button>
      <Button
        aria-label={`Open proposing discussion for change in ${scope}`}
        onClick={() => {
          onDiscussion(entry);
        }}
      >
        In discussion
      </Button>
    </div>
  );
}
