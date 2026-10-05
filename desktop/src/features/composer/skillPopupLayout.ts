/**
 * Where the skill suggestions go (`conversations-review.md` §7): above the field by default, below
 * when there is more room, lined up with the caret, never wider than the field, kept inside the
 * window and hidden when less than 24 px of it would show.
 */
export const rowHeight = 46;
export const rowGap = 2;
export const popupPadding = 4;
/** The room a diagnostics line takes under the list. */
export const diagnosticsHeight = 44;
const gap = 6;
const windowMargin = 8;
const minimumVisibleHeight = 24;
const minimumFieldWidthForInset = 320;
const minimumPopupWidth = 300;
const maximumHeight = 260;

/** A rectangle in window coordinates. */
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The popup's frame in window coordinates, or `null` when it does not fit. */
export interface PopupFrame {
  left: number;
  top: number;
  width: number;
  height: number;
  placement: "above" | "below";
}

/** The list's own height for `rows` suggestions (at least a "No matching skills" line). */
export function listHeight(rows: number, hasDiagnostics: boolean): number {
  const content =
    Math.max(1, rows) * (rowHeight + rowGap) + popupPadding * 2 + (hasDiagnostics ? diagnosticsHeight : 0);
  return Math.min(maximumHeight, Math.max(54, content));
}

/** Places a list of `desired` height for `field`, with the caret at window x `caretX`. */
export function placePopup(
  field: Box,
  caretX: number,
  window: { width: number; height: number },
  desired: number,
): PopupFrame | null {
  const inset =
    field.width < minimumFieldWidthForInset
      ? 0
      : Math.min(Math.max(0, caretX - field.left), Math.max(0, field.width - minimumPopupWidth));
  const width = Math.min(field.width - inset - 4, window.width - windowMargin * 2);
  const left = Math.min(Math.max(windowMargin, field.left + inset), window.width - windowMargin - width);
  const roomAbove = field.top - gap - windowMargin;
  const roomBelow = window.height - (field.top + field.height) - gap - windowMargin;
  const placement = roomAbove >= desired || roomAbove >= roomBelow ? "above" : "below";
  const height = Math.min(desired, placement === "above" ? roomAbove : roomBelow);
  if (height < minimumVisibleHeight || width <= 0) return null;
  const top = placement === "above" ? field.top - gap - height : field.top + field.height + gap;
  return { left, top, width, height, placement };
}
