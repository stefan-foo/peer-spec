/**
 * Where the stage's side panel goes (SPEC-024 design §25, §26): the properties panel and Version
 * history share one place at the stage's right edge, left of the floating Discussions panel with a
 * gap. While the design keeps a usable width beside it the panel is docked (the stage keeps its room
 * free); in a stage too narrow for that it lies over the design instead, so the design is never
 * squeezed to nothing. Pure.
 */

/** The panel's width when there is room for it. */
const preferredWidth = 300;
/** The narrowest the panel gets before it may cover the Discussions panel's edge. */
const minimumWidth = 220;
/** The gap around the panel. */
const gap = 8;
/** The narrowest design the panel docks beside; below it the panel lies over the design. */
const minimumDesignWidth = 360;
/** The stage's own padding at its start edge. */
const stagePadding = 16;

/** The panel's place in the stage, in CSS pixels. */
export interface SidePanelLayout {
  width: number;
  /** From the stage's right edge to the panel's. */
  end: number;
  /** The stage keeps the panel's room free; otherwise the panel lies over the design. */
  docked: boolean;
  /** The width at the stage's right edge that the panel and the Discussions panel take. */
  occupied: number;
}

/** The panel's place in a stage `stageWidth` wide whose right `covered` pixels the Discussions panel covers. */
export function sidePanelLayout(stageWidth: number, covered: number): SidePanelLayout {
  const width = Math.max(Math.min(preferredWidth, stageWidth - covered - 2 * gap), Math.min(minimumWidth, stageWidth - 2 * gap));
  const end = Math.max(gap, Math.min(covered + gap, stageWidth - width - gap));
  const occupied = end + width + gap;
  return { width, end, docked: stageWidth - occupied - stagePadding >= minimumDesignWidth, occupied };
}
