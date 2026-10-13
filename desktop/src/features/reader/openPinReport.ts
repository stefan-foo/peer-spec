import type { TetherRect } from "../discussions/tetherEnds";

/**
 * The open discussion's pin from a core-validated `focusedDiscussionPlacement` report: in the
 * frame's client coordinates with the reading column's right edge, or `null` while the frame does
 * not draw it (or the discussion tether is off in the frame). A higher `sequence` is newer.
 */
export interface OpenPinReport {
  generation: string;
  sequence: number;
  markerID: string;
  pin: (TetherRect & { columnRight: number }) | null;
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** The report in `payload`, or `null` when it is not one. */
export function parseOpenPinReport(payload: unknown): OpenPinReport | null {
  if (typeof payload !== "object" || payload === null) return null;
  const { generation, sequence, markerID, pin } = payload as Record<string, unknown>;
  if (typeof generation !== "string" || !finite(sequence) || typeof markerID !== "string") return null;
  if (pin === null) return { generation, sequence, markerID, pin: null };
  if (typeof pin !== "object") return null;
  const { x, y, width, height, columnRight } = pin as Record<string, unknown>;
  if (!finite(x) || !finite(y) || !finite(width) || !finite(height) || !finite(columnRight)) return null;
  return { generation, sequence, markerID, pin: { x, y, width, height, columnRight } };
}
