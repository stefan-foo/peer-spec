import type { DiscussionAnchor, SourceSpan } from "../../generated/bindings";
import { attachmentOf } from "../discussions/discussionModel";

/** A source span as the reader maps passages into it: its saved bytes, rendered text and kind. */
export type MappedSpan = Pick<SourceSpan, "start_utf8" | "end_utf8" | "text" | "kind">;

/**
 * A passage as renderer endpoints: UTF-16 offsets into source spans' rendered text. A whole diagram
 * is its one span with zero offsets.
 */
export interface RenderedRange {
  startSpan: number;
  startOffset: number;
  endSpan: number;
  endOffset: number;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * The source map of one shown document revision, built once per reading: finds the spans a source
 * byte range covers and maps source bytes to rendered offsets. Spans in source order (the core emits
 * them as it parses) are searched by bisection; a map whose spans are out of order is scanned in
 * full, since the core does not promise an order.
 */
export class SourceSpanMap {
  readonly relativePath: string;
  readonly revision: string;
  readonly spans: ReadonlyArray<MappedSpan>;
  private readonly ordered: boolean;
  /** Each span's text as UTF-8, encoded the first time an endpoint falls in it. */
  private readonly encoded = new Map<number, Uint8Array>();

  constructor(relativePath: string, revision: string, spans: ReadonlyArray<MappedSpan>) {
    this.relativePath = relativePath;
    this.revision = revision;
    this.spans = spans;
    this.ordered = spans.every((span, index) => {
      const previous = spans[index - 1];
      return (
        previous === undefined ||
        (previous.start_utf8 <= span.start_utf8 && previous.end_utf8 <= span.end_utf8)
      );
    });
  }

  /** The first and last span the source bytes `start..end` overlap; `null` when none does. */
  covered(start: number, end: number): { first: number; last: number } | null {
    const overlaps = (span: MappedSpan) => span.start_utf8 < end && start < span.end_utf8;
    if (!this.ordered) {
      const first = this.spans.findIndex(overlaps);
      if (first < 0) return null;
      let last = first;
      this.spans.forEach((span, index) => {
        if (overlaps(span)) last = index;
      });
      return { first, last };
    }
    // Ends and starts both ascend, so the overlapping spans are one run: from the first that ends
    // after `start` to the last that starts before `end`.
    const first = this.firstIndex((span) => span.end_utf8 > start);
    const last = this.firstIndex((span) => span.start_utf8 >= end) - 1;
    return first <= last ? { first, last } : null;
  }

  /**
   * The span nearest the source byte `byte` when none covers it (a blank line, a code fence): the
   * first one after it in the source, else the last one before it; `null` without spans.
   */
  nearest(byte: number): number | null {
    let following: { index: number; start: number } | null = null;
    let preceding: { index: number; end: number } | null = null;
    for (const [index, span] of this.spans.entries()) {
      if (span.end_utf8 > byte) {
        if (following === null || span.start_utf8 < following.start) {
          following = { index, start: span.start_utf8 };
        }
      } else if (preceding === null || span.end_utf8 > preceding.end) {
        preceding = { index, end: span.end_utf8 };
      }
    }
    return (following ?? preceding)?.index ?? null;
  }

  /**
   * The UTF-16 offset in a span's rendered text of the source byte `byte`. A span whose text is
   * exactly its source (as many bytes) maps byte for byte; a transformed one (escapes, entities)
   * has no partial mapping, so an endpoint inside it takes the span's start or end, as the core's
   * rendered-selection resolution does.
   */
  renderedOffset(index: number, byte: number, edge: "start" | "end"): number {
    const span = this.spans[index];
    if (span === undefined) throw new RangeError(`the source map has no span ${String(index)}`);
    let text = this.encoded.get(index);
    if (text === undefined) {
      text = encoder.encode(span.text);
      this.encoded.set(index, text);
    }
    if (text.length !== span.end_utf8 - span.start_utf8) return edge === "start" ? 0 : span.text.length;
    const within = Math.min(Math.max(byte - span.start_utf8, 0), text.length);
    return decoder.decode(text.subarray(0, within)).length;
  }

  /** The first index whose span satisfies `after` (monotonic over ordered spans), or the length. */
  private firstIndex(after: (span: MappedSpan) => boolean): number {
    let low = 0;
    let high = this.spans.length;
    while (low < high) {
      const middle = (low + high) >>> 1;
      const span = this.spans[middle];
      if (span !== undefined && after(span)) high = middle;
      else low = middle + 1;
    }
    return low;
  }
}

/**
 * An inline discussion's passage in the shown document: the first and last source span it touches
 * and its renderer endpoints. Discussion markers, passage ends for the overview and pins all derive
 * from it.
 */
export interface AnchoredSpan {
  id: string;
  startSpan: number;
  endSpan: number;
  range: RenderedRange;
}

/**
 * The passages of the shown document: each discussion whose current, core-verified attachment lies
 * in this exact revision of this file and covers a source span. An unattached, stale or empty
 * passage, or one in another file, has none.
 */
export function anchoredSpans(
  anchors: Iterable<readonly [string, DiscussionAnchor]>,
  source: SourceSpanMap,
): AnchoredSpan[] {
  const anchored: AnchoredSpan[] = [];
  for (const [id, anchor] of anchors) {
    const attachment = attachmentOf(anchor);
    if (
      attachment.kind !== "attached" ||
      attachment.path !== source.relativePath ||
      attachment.revision !== source.revision ||
      attachment.start >= attachment.end
    ) {
      continue;
    }
    const covered = source.covered(attachment.start, attachment.end);
    if (covered === null) continue;
    const { first: startSpan, last: endSpan } = covered;
    const range =
      source.spans[startSpan]?.kind === "Diagram"
        ? { startSpan, startOffset: 0, endSpan: startSpan, endOffset: 0 }
        : {
            startSpan,
            startOffset: source.renderedOffset(startSpan, attachment.start, "start"),
            endSpan,
            endOffset: source.renderedOffset(endSpan, attachment.end, "end"),
          };
    anchored.push({ id, startSpan, endSpan, range });
  }
  return anchored;
}
