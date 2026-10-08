/** Extents measured by the renderer in its current document layout (`scrollOverview`). */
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
