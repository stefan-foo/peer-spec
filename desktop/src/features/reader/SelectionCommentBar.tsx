import { Tooltip } from "../../components";
import { type PointerMode, type TargetRect, pointerModeChoices } from "./commentTarget";

/** Room the bar keeps above the selection it belongs to. */
const barOffset = 32;

/**
 * Where a selection bar lies in the scroll content for a selection at `rect`: just above its top-left
 * edge, kept inside the content. `width` (when the bar's width is known) also keeps its right edge in.
 */
export function selectionBarPosition(rect: TargetRect, width = 0): { left: number; top: number } {
  const farthest = Math.max(0, rect.frameWidth - width);
  return { left: Math.min(Math.max(0, rect.left), farthest), top: Math.max(0, rect.top - barOffset) };
}

/**
 * The small bar over a text selection outside pointer mode (SPEC-015 REQ-090.3, SPEC-020 D3): Chat
 * (C) and Your agent (A) open the composer on the selection to that recipient. The keys work in the
 * document without the bar (the renderer frame posts them as a target). Reference in message puts
 * a `#` reference to the selection in the open discussion's composer (SPEC-018 D19); without an
 * open discussion it is unavailable and its tooltip says why.
 */
export function SelectionCommentBar({
  rect,
  onChoose,
  onReference,
}: {
  /** The selection's rectangle in the scroll content. */
  rect: TargetRect;
  onChoose: (mode: PointerMode) => void;
  /** References the selection in the open discussion; `null` while no discussion is open. */
  onReference: (() => void) | null;
}) {
  return (
    <div
      className="selection-comment-bar"
      role="toolbar"
      aria-label="Discuss the selection"
      style={selectionBarPosition(rect)}
    >
      {pointerModeChoices.map(({ mode, key, label, action }) => (
        <Tooltip key={mode} label={`${action} about the selection`} shortcut={key}>
          {({ ref, describedBy }) => (
            <button
              ref={ref}
              type="button"
              className="selection-comment-choice"
              aria-label={label}
              aria-describedby={describedBy}
              aria-keyshortcuts={key}
              onMouseDown={(event) => {
                // The frame keeps its selection while the bar is used.
                event.preventDefault();
              }}
              onClick={() => {
                onChoose(mode);
              }}
            >
              {label}
              <kbd>{key}</kbd>
            </button>
          )}
        </Tooltip>
      ))}
      <Tooltip
        label={
          onReference === null
            ? "Open a discussion to reference the selection in it"
            : "Reference the selection in the open discussion"
        }
      >
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="selection-comment-choice"
            aria-describedby={describedBy}
            aria-disabled={onReference === null || undefined}
            onMouseDown={(event) => {
              event.preventDefault();
            }}
            onClick={() => {
              onReference?.();
            }}
          >
            Reference in message
          </button>
        )}
      </Tooltip>
    </div>
  );
}
