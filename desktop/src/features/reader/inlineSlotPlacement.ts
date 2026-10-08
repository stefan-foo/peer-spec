/** Host-coordinate rectangles from a core-validated inlineSlots report. Scroll moves them with the iframe. */
export interface SlotRect {
  id: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

export function parseInlineSlots(payload: unknown): { generation: string; slots: SlotRect[] } | null {
  if (typeof payload !== "object" || payload === null) return null;
  const report = payload as Record<string, unknown>;
  if (typeof report["generation"] !== "string" || !Array.isArray(report["slots"])) return null;
  const slots: SlotRect[] = [];
  for (const value of report["slots"] as unknown[]) {
    if (typeof value !== "object" || value === null) return null;
    const slot = value as Record<string, unknown>;
    const { id, x, y, width, height } = slot;
    if (
      typeof id !== "string" ||
      typeof x !== "number" ||
      typeof y !== "number" ||
      typeof width !== "number" ||
      typeof height !== "number" ||
      ![x, y, width, height].every(Number.isFinite)
    )
      return null;
    slots.push({ id, left: x, top: y, width, height });
  }
  return { generation: report["generation"], slots };
}
