import { useLayoutEffect, useRef, useState } from "react";

import { Button, Icon, IconButton, MenuButton, Tooltip } from "../../components";
import type { OutstandingSuggestion } from "./specificationReview";

/**
 * The review pill floating at the bottom of the document while a review is open (SPEC-015,
 * SPEC-020 D8; prototype `.revbar`): "Change N of M · k left · file", previous and next, Reject and
 * Accept for the focused change (the same held, undoable decision as the R and A keys), Accept all
 * and Done, which ends the review; Reject all sits in its ⋯ menu.
 * Counts and bulk scope describe the exact outstanding core previews shown.
 */
export function ReviewBar({
  counts,
  outstanding,
  unplaced,
  busy,
  source,
  canShowRead,
  file,
  wholeFile,
  position,
  canPrevious,
  canNext,
  onPrevious,
  onNext,
  onShowRead,
  focused,
  onDecideFocused,
  onDecide,
  onExactSource,
  onDone,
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
  /** The document the bar floats over, or the focused whole-file change's path. */
  file: string;
  /** The focused added, deleted or renamed file (reviewed as one block), or `null`. */
  wholeFile: { label: string; path: string; onShow: () => void } | null;
  /** The focused change among the traversable ones, or `null` while none is focused. */
  position: { index: number; total: number } | null;
  canPrevious: boolean;
  canNext: boolean;
  onPrevious: () => void;
  onNext: () => void;
  onShowRead: () => void;
  /** Which decisions the focused change offers; both false without a focused change. */
  focused: { accept: boolean; reject: boolean };
  onDecideFocused: (kind: "accept" | "reject") => void;
  onDecide: (kind: "acceptAll" | "reject") => void;
  onExactSource: (suggestion: OutstandingSuggestion) => void;
  /** Ends the review: the document stops showing the pending changes. */
  onDone: () => void;
  canAccept: boolean;
  canReject: boolean;
  announcement: string;
}) {
  const bar = useRef<HTMLDivElement>(null);
  const lastFocused = useRef<HTMLButtonElement | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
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
          {position === null ? (
            <span className="reader-review-total">
              {changes === 1 ? "1 change" : `${String(changes)} changes`}
            </span>
          ) : (
            <span
              className="reader-review-position"
              aria-label={`Change ${String(position.index)} of ${String(position.total)}`}
            >
              Change {position.index} of {position.total}
            </span>
          )}
          <small>
            {changes} left · {file}
          </small>
        </span>
        {source ? (
          <Button disabled={busy || !canShowRead} onClick={onShowRead}>
            Show in Read
          </Button>
        ) : (
          <>
            <IconButton
              variant="toolbar"
              size="small"
              label="Previous suggested change"
              shortcut="[ or K"
              icon={<Icon name="back" />}
              disabled={busy || !canPrevious}
              onClick={onPrevious}
            />
            <IconButton
              variant="toolbar"
              size="small"
              label="Next suggested change"
              shortcut="] or J"
              icon={<Icon name="disclosure" />}
              disabled={busy || !canNext}
              onClick={onNext}
            />
            <Button
              variant="borderless"
              aria-label="Reject the focused change"
              aria-keyshortcuts="R"
              title="Reject the suggestion of the focused change (R)"
              disabled={busy || !focused.reject}
              onClick={() => {
                onDecideFocused("reject");
              }}
            >
              Reject <kbd>R</kbd>
            </Button>
            <Button
              variant="prominent"
              aria-label="Accept the focused change"
              aria-keyshortcuts="A"
              title="Accept the focused change (A)"
              disabled={busy || !focused.accept}
              onClick={() => {
                onDecideFocused("accept");
              }}
            >
              Accept <kbd>A</kbd>
            </Button>
          </>
        )}
        <Tooltip label={`Accept all ${scope} in this specification`}>
          {({ ref, describedBy }) => (
            <Button
              ref={ref}
              variant="borderless"
              disabled={busy || !canAccept}
              aria-label={`Accept all ${scope} in this specification`}
              aria-describedby={describedBy}
              onClick={() => {
                onDecide("acceptAll");
              }}
            >
              Accept all
            </Button>
          )}
        </Tooltip>
        <Button variant="borderless" disabled={busy} onClick={onDone}>
          Done
        </Button>
        <MenuButton
          label="More review actions"
          icon={<Icon name="more" />}
          variant="toolbar"
          open={menuOpen}
          onOpenChange={setMenuOpen}
          actions={[
            {
              label: `Reject all ${String(outstanding)} ${outstanding === 1 ? "suggestion" : "suggestions"}`,
              destructive: true,
              disabled: busy || !canReject,
              onSelect: () => {
                onDecide("reject");
              },
            },
          ]}
        />
      </div>
      {wholeFile !== null && (
        <div className="reader-review-file">
          <Icon name="document" size={12} />
          <span className="reader-review-file-kind">{wholeFile.label}</span>
          <span className="reader-review-file-path" title={wholeFile.path}>
            {wholeFile.path}
          </span>
          <Button variant="borderless" onClick={wholeFile.onShow}>
            Review exact source
          </Button>
        </div>
      )}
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
