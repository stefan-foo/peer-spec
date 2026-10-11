import type { PointerMode, TargetRect } from "./commentTarget";

const choices: ReadonlyArray<{ mode: PointerMode; key: string; label: string }> = [
  { mode: "comment", key: "C", label: "Comment" },
  { mode: "ask", key: "A", label: "Ask" },
  { mode: "edit", key: "E", label: "Edit" },
];

/** Room the bar keeps above the selection it belongs to. */
const barOffset = 32;

/**
 * The small bar over a text selection outside pointer mode (SPEC-015 REQ-090.3): Comment (C),
 * Ask (A) and Edit (E) open the composer on the selection in that mode. The keys work in the
 * document without the bar (the renderer frame posts them as a target).
 */
export function SelectionCommentBar({
  rect,
  onChoose,
}: {
  /** The selection's rectangle in the scroll content. */
  rect: TargetRect;
  onChoose: (mode: PointerMode) => void;
}) {
  return (
    <div
      className="selection-comment-bar"
      role="toolbar"
      aria-label="Discuss the selection"
      style={{ left: Math.max(0, rect.left), top: Math.max(0, rect.top - barOffset) }}
    >
      {choices.map(({ mode, key, label }) => (
        <button
          key={mode}
          type="button"
          className="selection-comment-choice"
          aria-label={label}
          aria-keyshortcuts={key}
          title={`${label} on the selection (${key})`}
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
      ))}
    </div>
  );
}
