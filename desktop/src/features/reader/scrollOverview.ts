import type { DiscussionAnchor } from "../../generated/bindings";
import { attachmentOf, type MarkerDocument } from "../discussions/discussionModel";

/** The last span touched by each verified passage, including multi-block selections. */
export function discussionEndSpans(
  anchors: Iterable<readonly [string, DiscussionAnchor]>,
  document: MarkerDocument,
): Record<string, number> {
  const ends: Record<string, number> = {};
  for (const [id, anchor] of anchors) {
    const attachment = attachmentOf(anchor);
    if (
      attachment.kind !== "attached" ||
      attachment.path !== document.relativePath ||
      attachment.revision !== document.revision ||
      attachment.start >= attachment.end
    )
      continue;
    let index = -1;
    document.spans.forEach((span, at) => {
      if (span.start_utf8 < attachment.end && attachment.start < span.end_utf8) index = at;
    });
    if (index >= 0) ends[id] = index;
  }
  return ends;
}

/** Extents measured by the renderer in its current document layout. */
export interface ScrollOverviewReport {
  generation: string;
  height: number;
  markers: Readonly<Record<string, { start: number; end: number }>>;
}

/** Reads a `scrollOverview` message; `null` when it is not one the renderer could have sent. */
export function parseScrollOverview(payload: unknown): ScrollOverviewReport | null {
  if (typeof payload !== "object" || payload === null) return null;
  const { generation, height, markers } = payload as Record<string, unknown>;
  if (
    typeof generation !== "string" ||
    typeof height !== "number" ||
    !Number.isFinite(height) ||
    height <= 0 ||
    typeof markers !== "object" ||
    markers === null
  )
    return null;
  const extents: Record<string, { start: number; end: number }> = {};
  for (const [id, value] of Object.entries(markers)) {
    if (typeof value !== "object" || value === null) return null;
    const { start, end } = value as Record<string, unknown>;
    if (
      typeof start !== "number" ||
      typeof end !== "number" ||
      !Number.isFinite(start) ||
      !Number.isFinite(end) ||
      start < 0 ||
      end > 1 ||
      end < start
    )
      return null;
    extents[id] = { start, end };
  }
  return { generation, height, markers: extents };
}
