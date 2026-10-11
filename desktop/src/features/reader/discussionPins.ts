import type { DiscussionAnchor, DiscussionSummary, SourceSpan } from "../../generated/bindings";
import { attachmentOf } from "../discussions/discussionModel";

/** What a pin says about its discussion: the renderer rings and colours it by this. */
export type DiscussionPinState = "needsYou" | "review" | "open" | "draft";

/**
 * One anchored discussion as the renderer's `setDiscussionPins` takes it (SPEC-015 REQ-090.6): its
 * passage as renderer endpoints (UTF-16 offsets into source spans' text; a whole diagram is one
 * span with zero offsets), its title, the starter's initials and its state.
 */
export interface DiscussionPin {
  markerID: string;
  range: { startSpan: number; startOffset: number; endSpan: number; endOffset: number };
  label: string;
  /** `null` when the starter is not known: the renderer shows a discussion glyph instead. */
  initials: string | null;
  state: DiscussionPinState;
}

/** The shown document a pin's passage is mapped into: this exact revision and its source map. */
export interface PinDocument {
  relativePath: string;
  revision: string;
  spans: ReadonlyArray<Pick<SourceSpan, "start_utf8" | "end_utf8" | "text" | "kind">>;
}

/** An anchored discussion to pin: posted (with its summary) or an unposted draft (`summary: null`). */
export interface PinnedDiscussion {
  id: string;
  anchor: DiscussionAnchor;
  summary: DiscussionSummary | null;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * The UTF-16 offset in a span's rendered text of the source byte `byte`. A span whose text is
 * exactly its source (as many bytes) maps byte for byte; a transformed one (escapes, entities)
 * has no partial mapping, so an endpoint inside it takes the span's start or end, as the core's
 * rendered-selection resolution does.
 */
function renderedOffset(span: PinDocument["spans"][number], byte: number, edge: "start" | "end"): number {
  const text = encoder.encode(span.text);
  if (text.length !== span.end_utf8 - span.start_utf8) return edge === "start" ? 0 : span.text.length;
  const within = Math.min(Math.max(byte - span.start_utf8, 0), text.length);
  return decoder.decode(text.subarray(0, within)).length;
}

function pinState(summary: DiscussionSummary | null): DiscussionPinState {
  if (summary === null) return "draft";
  if (summary.group === "NeedsInput") return "needsYou";
  if (summary.group === "ReadyForReview") return "review";
  return "open";
}

/**
 * The pins of the shown document: each discussion whose current, core-verified attachment lies in
 * this exact revision of this file, mapped to the source spans its passage covers. A resolved,
 * unattached or stale discussion has no pin. The summaries name no starter, so no pin carries
 * initials yet.
 */
export function discussionPins(
  discussions: Iterable<PinnedDiscussion>,
  document: PinDocument,
): DiscussionPin[] {
  const pins: DiscussionPin[] = [];
  for (const { id, anchor, summary } of discussions) {
    if (summary?.resolved === true) continue;
    const attachment = attachmentOf(anchor);
    if (
      attachment.kind !== "attached" ||
      attachment.path !== document.relativePath ||
      attachment.revision !== document.revision ||
      attachment.start >= attachment.end
    ) {
      continue;
    }
    const covered = (span: PinDocument["spans"][number]) =>
      span.start_utf8 < attachment.end && attachment.start < span.end_utf8;
    const startSpan = document.spans.findIndex(covered);
    if (startSpan < 0) continue;
    let endSpan = startSpan;
    document.spans.forEach((span, index) => {
      if (covered(span)) endSpan = index;
    });
    const first = document.spans[startSpan];
    const last = document.spans[endSpan];
    if (first === undefined || last === undefined) continue;
    const range =
      first.kind === "Diagram"
        ? { startSpan, startOffset: 0, endSpan: startSpan, endOffset: 0 }
        : {
            startSpan,
            startOffset: renderedOffset(first, attachment.start, "start"),
            endSpan,
            endOffset: renderedOffset(last, attachment.end, "end"),
          };
    pins.push({
      markerID: id,
      range,
      label: summary?.title ?? "Draft discussion",
      initials: null,
      state: pinState(summary),
    });
  }
  return pins;
}
