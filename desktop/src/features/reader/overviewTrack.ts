/**
 * The arithmetic of the Document view's overview track (REQ-097.5): where the visible part of the
 * scroll content lies on the track, how a pointer on the track maps back to a scroll offset, and
 * where a mark of the renderer's report lies once the scroll content is taller than the document.
 * All lengths are CSS pixels except where a result says fractions.
 */

/** The lengths the geometry depends on, measured when the scroller, its content or the track resizes. */
export interface TrackMetrics {
  /** The track's height. */
  track: number;
  /** The scroller's visible height. */
  viewport: number;
  /** The scroller's full content height. */
  content: number;
}

/** The least height of the visible part on the track, so that it stays a pointer target. */
export const minimumThumbHeight = 24;

/** The visible part on the track. */
export interface Thumb {
  top: number;
  height: number;
}

/** The visible part for scroll offset `scrollTop`; `null` when the content fits and nothing scrolls. */
export function thumbOf(metrics: TrackMetrics, scrollTop: number): Thumb | null {
  const { track, viewport, content } = metrics;
  if (track <= 0 || viewport <= 0 || content <= viewport) return null;
  const height = Math.min(track, Math.max(minimumThumbHeight, (track * viewport) / content));
  const travel = track - height;
  const range = content - viewport;
  const share = Math.min(1, Math.max(0, scrollTop / range));
  return { top: travel * share, height };
}

/**
 * The scroll offset at which the visible part's top lies at `thumbTop` on the track (clamped to the
 * track). Dragging maps the pointer through this with the grab offset kept, and a click on the
 * track maps its position through it with the part centred on the pointer.
 */
export function scrollTopForThumbTop(metrics: TrackMetrics, thumbTop: number): number {
  const thumb = thumbOf(metrics, 0);
  if (thumb === null) return 0;
  const travel = metrics.track - thumb.height;
  if (travel <= 0) return 0;
  const share = Math.min(1, Math.max(0, thumbTop / travel));
  return share * (metrics.content - metrics.viewport);
}

/**
 * The share of the scroll content that the document (the frame) takes. The renderer reports mark
 * extents as fractions of the document; the scroll content can exceed it by the room kept after it,
 * so the marks lie in the leading `share` of the track.
 */
export function documentShare(documentHeight: number, contentHeight: number): number {
  return contentHeight > 0 ? Math.min(1, documentHeight / contentHeight) : 1;
}
