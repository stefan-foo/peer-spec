import type { DiscussionSummary } from "../../generated/bindings";
import type { AnchoredSpan, RenderedRange } from "./anchoredSpans";

/** What a pin says about its discussion: the renderer rings and colours it by this. */
export type DiscussionPinState = "needsYou" | "review" | "open" | "draft";

/**
 * One anchored discussion as the renderer's `setDiscussionPins` takes it (SPEC-015 REQ-090.6): its
 * passage as renderer endpoints, its title, the starter's initials and its state.
 */
export interface DiscussionPin {
  markerID: string;
  range: RenderedRange;
  label: string;
  /** `null` when the starter is not known: the renderer shows a discussion glyph instead. */
  initials: string | null;
  state: DiscussionPinState;
}

/** A passage to pin: a posted discussion's (with its summary) or an unposted draft's (`summary: null`). */
export interface PinnedDiscussion {
  anchored: AnchoredSpan;
  summary: DiscussionSummary | null;
}

function pinState(summary: DiscussionSummary | null): DiscussionPinState {
  if (summary === null) return "draft";
  if (summary.group === "NeedsInput") return "needsYou";
  if (summary.group === "ReadyForReview") return "review";
  return "open";
}

/**
 * The pins of the shown document: one at the end of each anchored passage (`anchoredSpans`). A
 * resolved discussion has no pin. The summaries name no starter, so no pin carries initials yet.
 */
export function discussionPins(discussions: Iterable<PinnedDiscussion>): DiscussionPin[] {
  const pins: DiscussionPin[] = [];
  for (const { anchored, summary } of discussions) {
    if (summary?.resolved === true) continue;
    pins.push({
      markerID: anchored.id,
      range: anchored.range,
      label: summary?.title ?? "Draft discussion",
      initials: null,
      state: pinState(summary),
    });
  }
  return pins;
}
