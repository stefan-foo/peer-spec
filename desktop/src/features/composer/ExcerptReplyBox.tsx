import { type ReactElement, type RefObject, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import { ImeGuard } from "./imeGuard";

import "./excerptReplies.css";

/** Gap between the excerpt (or chip) the box belongs to and the box. */
const anchorGap = 6;

/**
 * The small box in which a reply to an excerpt is written (SPEC-033 REQ-250): the excerpt (two lines,
 * clipped) over a field that has the focus. Enter, or Add, confirms with the note, which may be empty;
 * Shift+Enter adds a line; Escape, Cancel, or a press outside closes it without adding anything. Escape
 * is handled here and stops there, so it never also leaves the thread or closes a side chat. The box is
 * a popover next to `anchor`: below it, or above it when there is no room, following it while the
 * transcript scrolls. It starts nothing; `onConfirm` is the caller's to act on. The same box edits the
 * note of a chip, with `confirmLabel` "Save".
 */
export function ExcerptReplyBox({
  excerpt,
  initialNote = "",
  confirmLabel = "Add",
  anchor,
  onConfirm,
  onCancel,
}: {
  excerpt: string;
  initialNote?: string;
  confirmLabel?: "Add" | "Save";
  /** The element the box sits next to: the selected text's rectangle, or the chip being edited. */
  anchor: RefObject<HTMLElement | null>;
  onConfirm: (note: string) => void;
  onCancel: () => void;
}): ReactElement {
  const box = useRef<HTMLDivElement>(null);
  const [ime] = useState(() => new ImeGuard());
  const [note, setNote] = useState(initialNote);
  const titleId = useId();
  useDismissOnOutsidePress(true, box, anchor, onCancel);
  useAnchoredOverlay(true, box, anchor, "start", anchorGap);
  return createPortal(
    <div
      ref={box}
      className="excerpt-reply-box"
      role="dialog"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      onKeyDown={(event) => {
        if (event.key === "Escape" && !ime.owns(event.nativeEvent)) {
          event.preventDefault();
          event.stopPropagation();
          onCancel();
        }
      }}
    >
      <span id={titleId} className="ps-visually-hidden">
        Reply to excerpt
      </span>
      <blockquote className="excerpt-reply-quote">{excerpt}</blockquote>
      <textarea
        ref={(element) => {
          // Opened by an explicit action, so the field takes the focus.
          element?.focus({ preventScroll: true });
        }}
        className="excerpt-reply-field"
        aria-label="Your note about the excerpt"
        rows={2}
        value={note}
        onChange={(event) => {
          setNote(event.target.value);
        }}
        onCompositionStart={() => {
          ime.start();
        }}
        onCompositionEnd={(event) => {
          ime.end(event.timeStamp);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.shiftKey && !ime.owns(event.nativeEvent)) {
            event.preventDefault();
            onConfirm(note.trim());
          }
        }}
      />
      <div className="excerpt-reply-actions">
        <Button size="small" onClick={onCancel}>
          Cancel
        </Button>
        <Button
          size="small"
          variant="prominent"
          title={`${confirmLabel} (Enter)`}
          onClick={() => {
            onConfirm(note.trim());
          }}
        >
          {confirmLabel}
        </Button>
      </div>
    </div>,
    document.body,
  );
}
