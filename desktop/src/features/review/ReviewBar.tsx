import { Button } from "../../components";
import type { OutstandingSuggestion } from "./specificationReview";

/** Pinned host toolbar; counts and bulk scope describe the exact outstanding core previews shown. */
export function ReviewBar({
  counts,
  outstanding,
  unplaced,
  busy,
  source,
  canShowRead,
  position,
  canPrevious,
  canNext,
  onPrevious,
  onNext,
  onShowRead,
  onDecide,
  onExactSource,
  canAccept,
  canReject,
  announcement,
}: {
  counts: readonly { path: string; count: number }[];
  outstanding: number;
  unplaced: readonly OutstandingSuggestion[];
  busy: boolean;
  source: boolean;
  canShowRead: boolean;
  /** The focused change among the traversable ones, or `null` while none is focused. */
  position: { index: number; total: number } | null;
  canPrevious: boolean;
  canNext: boolean;
  onPrevious: () => void;
  onNext: () => void;
  onShowRead: () => void;
  onDecide: (kind: "acceptAll" | "reject") => void;
  onExactSource: (suggestion: OutstandingSuggestion) => void;
  canAccept: boolean;
  canReject: boolean;
  announcement: string;
}) {
  const changes = counts.reduce((total, file) => total + file.count, 0);
  const scope = `${String(changes)} ${changes === 1 ? "change" : "changes"} in ${String(counts.length)} ${counts.length === 1 ? "file" : "files"}`;
  return (
    <div className="reader-review-bar" role="toolbar" aria-label="Review suggestions">
      <div className="reader-review-row">
        <span className="reader-review-counts">
          {counts
            .map(({ path, count }) => `${String(count)} ${count === 1 ? "change" : "changes"} in ${path}`)
            .join(" · ")}
        </span>
        {source ? (
          <Button disabled={busy || !canShowRead} onClick={onShowRead}>
            Show in Read
          </Button>
        ) : (
          <>
            {position !== null && (
              <span
                className="reader-review-position"
                aria-label={`Change ${String(position.index)} of ${String(position.total)}`}
              >
                {position.index} of {position.total}
              </span>
            )}
            <Button
              aria-label="Previous suggested change"
              title="Previous suggested change ([ or K)"
              disabled={busy || !canPrevious}
              onClick={onPrevious}
            >
              Previous
            </Button>
            <Button
              aria-label="Next suggested change"
              title="Next suggested change (] or J)"
              disabled={busy || !canNext}
              onClick={onNext}
            >
              Next
            </Button>
          </>
        )}
        <Button
          disabled={busy || !canReject}
          aria-label={`Reject all ${String(outstanding)} suggestions in this specification`}
          title={`Reject all ${String(outstanding)} suggestions in this specification without changing source files`}
          onClick={() => {
            onDecide("reject");
          }}
        >
          Reject all
        </Button>
        <Button
          variant="prominent"
          disabled={busy || !canAccept}
          aria-label={`Accept all ${scope} in this specification`}
          title={`Accept all ${scope} in this specification`}
          onClick={() => {
            onDecide("acceptAll");
          }}
        >
          Accept all {changes}
        </Button>
      </div>
      {unplaced.length > 0 && (
        <div className="reader-review-unplaced">
          <span>
            {unplaced.length} {unplaced.length === 1 ? "suggestion cannot" : "suggestions cannot"} be shown in
            place ·
          </span>
          {unplaced.map((suggestion, index) => (
            <Button
              key={suggestion.presentation.detail.summary.proposal_id}
              variant="borderless"
              aria-label={`Review exact source for suggestion ${String(index + 1)}`}
              onClick={() => {
                onExactSource(suggestion);
              }}
            >
              Review exact source{unplaced.length > 1 ? ` ${String(index + 1)}` : ""}
            </Button>
          ))}
        </div>
      )}
      <span className="reader-review-announcement" aria-live="polite">
        {announcement}
      </span>
    </div>
  );
}
