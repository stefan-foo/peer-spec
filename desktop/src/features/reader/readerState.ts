/**
 * Presentation state of the reader that outlives one document view: the presentation mode, the
 * magnification and the reading positions (SPEC-008 T2.9, D25). All of it is in memory for the
 * window's lifetime, as in the native app (`reader.md` §5, §10): reading positions survive
 * navigation, not a restart. It holds no domain rule; the core owns documents and their kinds.
 */

/** How a document is presented: rendered by the content surface, or as its saved source. */
export type ReaderMode = "read" | "source";

/** Magnification limits and step of the native reader (`ReaderMagnification.swift`). */
export const zoomLimits = { minimum: 0.5, maximum: 4, step: 1.2, actual: 1 } as const;

/** The magnification after zooming in (`direction` 1) or out (-1) by one step, kept within limits. */
export function steppedZoom(zoom: number, direction: 1 | -1): number {
  const next = direction === 1 ? zoom * zoomLimits.step : zoom / zoomLimits.step;
  return Math.min(zoomLimits.maximum, Math.max(zoomLimits.minimum, next));
}

/** A magnification as the toolbar shows it. */
export function zoomLabel(zoom: number): string {
  return `${String(Math.round(zoom * 100))}%`;
}

/** Where a view was scrolled to, in its own CSS pixels. */
export interface ScrollPosition {
  x: number;
  y: number;
}

/** What identifies a document within the window: its specification and its inventory path. */
export interface DocumentKey {
  specificationId: string;
  path: string;
}

/**
 * The identity of a discussion's transcript among the views whose reading position is kept: the
 * discussion's id in place of a specification, and an empty path, which no inventory path is.
 */
export function transcriptKey(conversationId: string): DocumentKey {
  return { specificationId: conversationId, path: "" };
}

/**
 * The reading positions of this window, per document and per mode (a document keeps one position
 * for Read and another for Source). Positions are kept until the window closes.
 */
export class ReadingPositions {
  private readonly positions = new Map<string, ScrollPosition>();

  private static keyOf(document: DocumentKey, mode: ReaderMode): string {
    // A NUL cannot occur in a specification id or an inventory path.
    return `${document.specificationId}\u0000${document.path}\u0000${mode}`;
  }

  /** The saved position of `document` in `mode`, or `null` when it was never scrolled. */
  get(document: DocumentKey, mode: ReaderMode): ScrollPosition | null {
    return this.positions.get(ReadingPositions.keyOf(document, mode)) ?? null;
  }

  /** Remembers where `document` is scrolled to in `mode`. */
  set(document: DocumentKey, mode: ReaderMode, position: ScrollPosition): void {
    this.positions.set(ReadingPositions.keyOf(document, mode), position);
  }
}
