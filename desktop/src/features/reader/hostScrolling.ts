/**
 * The content surface, not its frame, owns vertical scrolling (desktop/DESIGN.md, improvement 56).
 * The content frame is sized to its document and sits in one scroll container of the host page with
 * the inline discussion card and the diagram controls, so the compositor moves them together and
 * nothing follows the document by messages while it scrolls. The frame reports its document's height
 * when its layout changes (`documentHeight`) and asks the surface to scroll; the surface tells it the
 * visible range (`setReaderViewport`). This file holds the arithmetic, not the surface.
 */

/** One `documentHeight` report of the frame. */
export interface DocumentHeightReport {
  /** Counts the frame's reports; a higher number is newer. */
  sequence: number;
  /** The document's height in CSS pixels. */
  height: number;
  /** The document offset the frame asks the surface to scroll to, or `null`. */
  scrollTo: number | null;
  /** Whether that scroll animates (keyboard scrolling) or jumps (restoring a place, find, links). */
  smooth: boolean;
}

function finite(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

/** The report a `documentHeight` payload carries, which the core has checked against the protocol. */
export function parseDocumentHeight(payload: unknown): DocumentHeightReport | null {
  const sequence = finite(field(payload, "sequence"));
  const height = finite(field(payload, "height"));
  const scrollTo = field(payload, "scrollTo");
  const smooth = field(payload, "smooth");
  if (sequence === null || height === null || typeof smooth !== "boolean") return null;
  if (scrollTo !== null && finite(scrollTo) === null) return null;
  return { sequence, height, scrollTo: scrollTo as number | null, smooth };
}

/**
 * Orders height reports, which can arrive out of order (the core checks each one asynchronously).
 * The newest height and the newest scroll request win separately, so a later report of a height
 * alone does not cancel an earlier request to scroll. A reloaded frame counts from 1 again, so
 * the order is reset when the frame is ready.
 */
export class DocumentHeightOrder {
  private heightSequence = 0;
  private scrollSequence = 0;

  /** The last scroll request applied, which the frame compares with its own (`setReaderViewport`). */
  get appliedScroll(): number {
    return this.scrollSequence;
  }

  /** Whether the height report `height` and the scroll request `scroll` (or newer ones) were applied. */
  covers(height: number, scroll: number): boolean {
    return this.heightSequence >= height && this.scrollSequence >= scroll;
  }

  reset(): void {
    this.heightSequence = 0;
    this.scrollSequence = 0;
  }

  /** What of `report` to apply: its height and its scroll request, each `null` when a newer one was applied. */
  take(report: DocumentHeightReport): { height: number | null; scrollTo: number | null } {
    const height = report.sequence > this.heightSequence ? report.height : null;
    if (height !== null) this.heightSequence = report.sequence;
    const scrollTo =
      report.scrollTo !== null && report.sequence > this.scrollSequence ? report.scrollTo : null;
    if (scrollTo !== null) this.scrollSequence = report.sequence;
    return { height, scrollTo };
  }
}

/**
 * The room kept after the document, in pixels, so that a card can hang below the last block and
 * that block can still be scrolled to the top. While a card is wanted it is one view tall. Then it
 * shrinks only as the reader scrolls out of it, so closing or deleting a card never makes the view
 * jump: `scrollTop` and `viewportHeight` are the scroll container's, `contentHeight` is where the
 * room starts (the frame's height).
 */
export function trailingSpace(
  current: number,
  reserving: boolean,
  scrollTop: number,
  viewportHeight: number,
  contentHeight: number,
): number {
  if (reserving) return viewportHeight;
  if (current <= 0) return 0;
  return Math.min(current, Math.max(0, Math.ceil(scrollTop + viewportHeight - contentHeight)));
}

/** The gap kept between a revealed card and the edge of the view. */
const revealMargin = 8;

/**
 * Where to scroll so that a card reaching from `top` to `bottom` (scroll content coordinates) is in
 * view, or `null` when it already is. A card taller than the view shows its bottom, where the
 * composer is.
 */
export function revealScrollTop(
  top: number,
  bottom: number,
  scrollTop: number,
  viewportHeight: number,
): number | null {
  if (bottom > scrollTop + viewportHeight - revealMargin) return bottom - viewportHeight + revealMargin;
  if (top < scrollTop + revealMargin) return top - revealMargin;
  return null;
}
