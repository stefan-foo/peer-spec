/**
 * The window's docked tools around the document (SPEC-015 DD-01). Each side region is beside the document
 * (it takes layout width) or over it (it opens over the content), and open or closed. The person
 * chooses whether a region is open and how wide it is; this file decides, from the window's width,
 * whether it sits beside the document or over it (REQ-086.3, SPEC-035 N7) and never changes the choices.
 */

/** The narrowest the document is laid out beside pinned regions (proposal §6.3). */
export const documentMinimum = 560;

/** Size limits of a docked region, in pixels along the resize axis. */
export interface SizeLimits {
  minimum: number;
  maximum: number;
  /** The size a double-click on the region's divider restores. */
  default: number;
}

/** The navigator's width limits and default, as the core keeps them (`NAVIGATOR_WIDTH`). */
export const navigatorWidth: SizeLimits = { minimum: 200, maximum: 360, default: 248 };

/** The Discussions panel's width limits and default, as the core keeps them (`DISCUSSIONS_PANEL_WIDTH`). */
export const panelWidth: SizeLimits = { minimum: 300, maximum: 1600, default: 360 };
/** The Git dock has its own compact range. */
export const gitWidth: SizeLimits = { minimum: 300, maximum: 520, default: 360 };

export const gitHeight: SizeLimits = { minimum: 230, maximum: 480, default: 280 };

/** Leave nearly half the window for the toolbar and the workspace above Git. */
export function gitHeightMaximum(windowHeight: number): number {
  return Math.min(gitHeight.maximum, Math.max(gitHeight.minimum, Math.floor(windowHeight * 0.55)));
}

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
  git: SideRegion;
}

/** The physical edge occupied by a side region in this window. */
export type RegionSide = "left" | "right";
export type DockEdge = RegionSide | "bottom";

/** The independently dockable workspace tools. */
export type DockRegion = "navigator" | "panel" | "git";

/** The edges available to each tool. */
export interface DockEdges {
  navigator: RegionSide;
  panel: RegionSide;
  git: DockEdge;
}

/** Picks the first open tool at each edge in the order they were brought forward. */
export function activeDockRegions(
  sides: Readonly<DockEdges>,
  order: readonly DockRegion[],
  open: Readonly<Record<DockRegion, boolean>>,
): Record<DockEdge, DockRegion | undefined> {
  return {
    left: order.find((region) => open[region] && sides[region] === "left"),
    right: order.find((region) => open[region] && sides[region] === "right"),
    bottom: open.git && sides.git === "bottom" ? "git" : undefined,
  };
}

export function oppositeSide(side: RegionSide): RegionSide {
  return side === "left" ? "right" : "left";
}

/** The edge a region occupies and how its control moves it. */
export interface RegionPlacement<Edge extends DockEdge = RegionSide> {
  side: Edge;
  onMove: (edge: DockEdge) => void;
}

/** `width` within `limits`. */
export function clampWidth(width: number, limits: SizeLimits): number {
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
  gitChoice: SideRegionChoice = { open: false, width: gitWidth.default },
): EffectiveLayout {
  const navigator = { pinned: true, width: navigatorChoice.width };
  const panel = { pinned: !floatPanel, width: panelChoice.width };
  const git = { pinned: !floatPanel, width: gitChoice.width };
  const regions = [
    { state: panel, choice: panelChoice, limits: panelWidth },
    { state: git, choice: gitChoice, limits: gitWidth },
    { state: navigator, choice: navigatorChoice, limits: navigatorWidth },
  ].filter(({ state, choice }) => state.pinned && choice.open);
  let remaining =
    windowWidth - documentMinimum - regions.reduce((width, { state }) => width + state.width, 0);
  for (const { state, limits } of regions) {
    if (remaining >= 0) break;
    const reclaimed = Math.min(state.width - limits.minimum, -remaining);
    state.width -= reclaimed;
    remaining += reclaimed;
  }
  regions.reverse();
  for (const { state, choice } of regions) {
    if (remaining >= 0) break;
    remaining += state.width;
    state.pinned = false;
    state.width = choice.width;
  }
  for (const { state, choice } of regions) {
    if (!state.pinned || remaining <= 0) continue;
    const restored = Math.min(choice.width - state.width, remaining);
    state.width += restored;
    remaining -= restored;
  }
  return { navigator, panel, git };
}

/**
 * Floating tools share the workspace below the title bar (after the navigator column). Leave
 * both 8px outer insets and a 48px strip of workspace reachable. Two floating tools can each
 * use half the remaining space; Discussions may also take the room a narrower Git panel leaves.
 */
export function floatingPanelSpace(workspace: number, oppositeDock: number, floatingGit: number) {
  const available = Math.max(0, Math.floor(workspace) - 2 * 8 - 48);
  const git = Math.min(floatingGit, Math.floor(available / 2));
  const maximum = Math.max(0, Math.min(panelWidth.maximum, available - Math.max(oppositeDock, git)));
  return { maximum, git };
}

/**
 * The widest a pinned region may be dragged in a window `windowWidth` wide while the other side
 * takes `otherRoom`: its maximum, less what the document needs to keep its minimum, and never
 * below the region's own minimum.
 */
export function draggableMaximum(windowWidth: number, otherRoom: number, limits: SizeLimits): number {
  return Math.min(limits.maximum, Math.max(limits.minimum, windowWidth - otherRoom - documentMinimum));
}
