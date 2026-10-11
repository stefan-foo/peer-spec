import { useLayoutEffect, useRef } from "react";

import { Button, Tooltip } from "../../components";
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
  const bar = useRef<HTMLDivElement>(null);
  const lastFocused = useRef<HTMLButtonElement | null>(null);
  // A step disables the control that took it (Next on the last change, every control while busy).
  // The focus then stays in the bar instead of falling to the page, so the review keys, which the
  // reader around the bar handles, keep working.
  useLayoutEffect(() => {
    const control = lastFocused.current;
    const active = document.activeElement;
    if (control?.disabled !== true || (active !== control && active !== document.body)) return;
    bar.current?.focus({ preventScroll: true });
  });
  const changes = counts.reduce((total, file) => total + file.count, 0);
  const scope = `${String(changes)} ${changes === 1 ? "change" : "changes"} in ${String(counts.length)} ${counts.length === 1 ? "file" : "files"}`;
  const fileCounts = counts
    .map(({ path, count }) => `${String(count)} ${count === 1 ? "change" : "changes"} in ${path}`)
    .join(" · ");
  return (
    <div
      ref={bar}
      className="reader-review-bar"
      role="toolbar"
      aria-label="Review suggestions"
      tabIndex={-1}
      onFocus={(event) => {
        if (event.target instanceof HTMLButtonElement) lastFocused.current = event.target;
      }}
    >
      <div className="reader-review-row">
        <span className="reader-review-counts" title={fileCounts}>
          {fileCounts}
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
                Change {position.index} of {position.total}
              </span>
            )}
            <Tooltip label="Previous suggested change" shortcut="[ or K">
              {({ ref, describedBy }) => (
                <Button
                  ref={ref}
                  aria-label="Previous suggested change"
                  aria-describedby={describedBy}
                  disabled={busy || !canPrevious}
                  onClick={onPrevious}
                >
                  Previous
                </Button>
              )}
            </Tooltip>
            <Tooltip label="Next suggested change" shortcut="] or J">
              {({ ref, describedBy }) => (
                <Button
                  ref={ref}
                  aria-label="Next suggested change"
                  aria-describedby={describedBy}
                  disabled={busy || !canNext}
                  onClick={onNext}
                >
                  Next
                </Button>
              )}
            </Tooltip>
          </>
        )}
        <Tooltip
          label={`Reject all ${String(outstanding)} suggestions in this specification without changing source files`}
        >
          {({ ref, describedBy }) => (
            <Button
              ref={ref}
              disabled={busy || !canReject}
              aria-label={`Reject all ${String(outstanding)} suggestions in this specification`}
              aria-describedby={describedBy}
              onClick={() => {
                onDecide("reject");
              }}
            >
              Reject all
            </Button>
          )}
        </Tooltip>
        <Tooltip label={`Accept all ${scope} in this specification`}>
          {({ ref, describedBy }) => (
            <Button
              ref={ref}
              variant="prominent"
              disabled={busy || !canAccept}
              aria-label={`Accept all ${scope} in this specification`}
              aria-describedby={describedBy}
              onClick={() => {
                onDecide("acceptAll");
              }}
            >
              Accept all {changes}
            </Button>
          )}
        </Tooltip>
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
