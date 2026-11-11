/**
 * The window's three regions (SPEC-015 DD-01): the navigator and Discussions panel on either
 * side of the document. Each side region is beside the document
 * (it takes layout width) or over it (it opens over the content), and open or closed. The person
 * chooses whether a region is open and how wide it is; this file decides, from the window's width,
 * whether it sits beside the document or over it (REQ-086.3, SPEC-035 N7) and never changes the choices.
 */

/** The narrowest the document is laid out beside pinned regions (proposal §6.3). */
export const documentMinimum = 560;

/** Width limits of a side region, in pixels. */
export interface WidthLimits {
  minimum: number;
  maximum: number;
  /** The width a double-click on the region's divider restores. */
  default: number;
}

/** The navigator's width limits and default, as the core keeps them (`NAVIGATOR_WIDTH`). */
export const navigatorWidth: WidthLimits = { minimum: 200, maximum: 360, default: 248 };

/** The Discussions panel's width limits and default, as the core keeps them (`DISCUSSIONS_PANEL_WIDTH`). */
export const panelWidth: WidthLimits = { minimum: 300, maximum: 520, default: 360 };

/** What the person chose for one side region. */
export interface SideRegionChoice {
  /** The region is shown; a closed region takes no room. */
  open: boolean;
  /** Saved width in pixels, within the region's limits. */
  width: number;
}

/** What a side region is in this window: the person's choice as the window's width allows it. */
export interface SideRegion {
  /** The region takes layout width beside the document; otherwise it opens over the content. */
  pinned: boolean;
  width: number;
}

/** The side regions a window shows. */
export interface EffectiveLayout {
  navigator: SideRegion;
  panel: SideRegion;
}

/** The physical edge occupied by a side region in this window. */
export type RegionSide = "left" | "right";

export function oppositeSide(side: RegionSide): RegionSide {
  return side === "left" ? "right" : "left";
}

/** The physical edge a side region occupies and how its control moves it. */
export interface RegionPlacement {
  side: RegionSide;
  onMove: (side: RegionSide) => void;
}

/** `width` within `limits`. */
export function clampWidth(width: number, limits: WidthLimits): number {
  return Math.min(limits.maximum, Math.max(limits.minimum, width));
}

/**
 * The side regions of a window `windowWidth` pixels wide (REQ-086.3, proposal §6.3). While the
 * document would be narrower than {@link documentMinimum}, room is taken in this order: the pinned
 * panel narrows down to its minimum, then the pinned navigator narrows down to its minimum, then the
 * navigator is unpinned, then the panel floats. A wider window gives the room back in the reverse
 * order, because the result depends only on the window's width and the choices. A closed region
 * takes no room and keeps its state. The result is never saved: it is what this width shows.
 */
export function effectiveLayout(
  windowWidth: number,
  navigatorChoice: SideRegionChoice,
  panelChoice: SideRegionChoice,
  floatPanel = false,
): EffectiveLayout {
  const navigator: SideRegion = {
    pinned: true,
    width: navigatorChoice.width,
  };
  const panel: SideRegion = {
    pinned: !floatPanel,
    width: panelChoice.width,
  };
  const navigatorRoom = (): number => (navigator.pinned && navigatorChoice.open ? navigator.width : 0);
  const panelRoom = (): number => (panel.pinned && panelChoice.open ? panel.width : 0);
  const excess = (): number => navigatorRoom() + panelRoom() + documentMinimum - windowWidth;

  if (excess() > 0 && panelRoom() > 0) {
    panel.width = Math.max(panelWidth.minimum, panel.width - excess());
  }
  if (excess() > 0 && navigatorRoom() > 0) {
    navigator.width = Math.max(navigatorWidth.minimum, navigator.width - excess());
  }
  if (excess() > 0 && navigatorRoom() > 0) {
    // Opened over the content, the navigator has the width the person gave it.
    navigator.pinned = false;
    navigator.width = navigatorChoice.width;
    // The room the navigator gave up goes back to the panel, up to the width the person gave it.
    if (panelRoom() > 0) {
      panel.width = Math.min(panelChoice.width, Math.max(panelWidth.minimum, windowWidth - documentMinimum));
    }
  }
  if (excess() > 0 && panelRoom() > 0) {
    panel.pinned = false;
    panel.width = panelChoice.width;
  }
  return { navigator, panel };
}

/**
 * The widest a pinned region may be dragged in a window `windowWidth` wide while the other side
 * takes `otherRoom`: its maximum, less what the document needs to keep its minimum, and never
 * below the region's own minimum.
 */
export function draggableMaximum(windowWidth: number, otherRoom: number, limits: WidthLimits): number {
  return Math.min(limits.maximum, Math.max(limits.minimum, windowWidth - otherRoom - documentMinimum));
}
