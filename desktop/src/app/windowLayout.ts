/**
 * The window's three regions (SPEC-015 DD-01): the navigator on the left, the document in the
 * middle and the Discussions panel on the right. Each side region is pinned (it takes layout width)
 * or unpinned (it opens over the content), and open or closed. The saved choices are the person's
 * (presentation preferences); this file decides what a window of a given width shows of them
 * (REQ-086.3) and never changes them.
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
  /** Saved: the region takes layout width instead of opening over the content. */
  pinned: boolean;
  /** The pinned region is shown; a closed region takes no room. */
  open: boolean;
  /** Saved width in pixels, within the region's limits. */
  width: number;
}

/** What a side region is in this window: the person's choice as the window's width allows it. */
export interface SideRegion {
  pinned: boolean;
  width: number;
  /** The region is unpinned only because the window is too narrow; the saved choice is pinned. */
  temporarilyUnpinned: boolean;
}

/** The side regions a window shows. */
export interface EffectiveLayout {
  navigator: SideRegion;
  panel: SideRegion;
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
 * takes no room and keeps its state. `panelFloated` (design mode, SPEC-024 REQ-178.6) floats the
 * panel at once, whatever the width. The result is never saved: it is what this width shows.
 */
export function effectiveLayout(
  windowWidth: number,
  navigatorChoice: SideRegionChoice,
  panelChoice: SideRegionChoice,
  panelFloated = false,
): EffectiveLayout {
  const navigator: SideRegion = {
    pinned: navigatorChoice.pinned,
    width: navigatorChoice.width,
    temporarilyUnpinned: false,
  };
  const panel: SideRegion = {
    pinned: panelChoice.pinned,
    width: panelChoice.width,
    temporarilyUnpinned: false,
  };
  if (panelFloated && panel.pinned) {
    panel.pinned = false;
    panel.temporarilyUnpinned = true;
  }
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
    navigator.temporarilyUnpinned = true;
    // The room the navigator gave up goes back to the panel, up to the width the person gave it.
    if (panelRoom() > 0) {
      panel.width = Math.min(panelChoice.width, Math.max(panelWidth.minimum, windowWidth - documentMinimum));
    }
  }
  if (excess() > 0 && panelRoom() > 0) {
    panel.pinned = false;
    panel.width = panelChoice.width;
    panel.temporarilyUnpinned = true;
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
