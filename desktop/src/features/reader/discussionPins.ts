import type { DiscussionSummary } from "../../generated/bindings";
import { initials } from "../collaboration/collaborationModel";
import { personColorOf } from "../collaboration/personColor";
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
  /** The starter's person colour (0 to 7), set exactly when `initials` is. */
  color: number | null;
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
 * Who a pin shows, as initials: a discussion a peer started always names the peer; the person's
 * own discussion names them only while the specification is shared or joined (`selfName`, `null`
 * otherwise or while they have no name), so a single-person specification keeps the glyph.
 */
function starterInitials(summary: DiscussionSummary | null, selfName: string | null): string | null {
  const starter = summary?.starter ?? null;
  if (starter === null) return null;
  if (!starter.is_self) return initials(starter.label);
  return selfName === null ? null : initials(selfName);
}


/**
 * The pins of the shown document: one at the end of each anchored passage (`anchoredSpans`). A
 * resolved discussion has no pin. `selfName` is the person's own name while the specification is
 * shared or joined, else `null` (see `starterInitials`). `ownPin` is this device's key pin, which
 * colours the person's own pins as it colours their messages and avatar (REQ-113.2).
 */
export function discussionPins(
  discussions: Iterable<PinnedDiscussion>,
  selfName: string | null,
  ownPin: string | null,
): DiscussionPin[] {
  const pins: DiscussionPin[] = [];
  for (const { anchored, summary } of discussions) {
    if (summary?.resolved === true) continue;
    const pinInitials = starterInitials(summary, selfName);
    const starter = summary?.starter ?? null;
    pins.push({
      markerID: anchored.id,
      range: anchored.range,
      label: summary?.title ?? "Draft discussion",
      initials: pinInitials,
      color: pinInitials === null || starter === null ? null : personColorOf(starter, ownPin),
      state: pinState(summary),
    });
  }
  return pins;
}
