/**
 * Where the discussion rail of the Document view goes (desktop/DESIGN.md improvement 71): the
 * margin beside the document's text column, and the height of each discussion's block in it. The
 * renderer measures every marked passage (`scrollOverview.ts`, as fractions of the document's height,
 * the same report the overview track draws); the rail places each entry at its passage's start;
 * the rail lies in the content surface's scroll container beside the frame, like the inline card,
 * so it scrolls with the text without any report. This file holds the arithmetic and the hand-off
 * from the surface to the rail, not the rail.
 */
import { createContext, useContext } from "react";

import type { ScrollOverviewReport } from "./scrollOverview";

/** What the content surface tells the rail it shows. */
export interface DiscussionRailHost {
  /**
   * The extent of each marked block of the shown render, by marker id; `null` before the renderer
   * measured the render (or while the surface is hidden).
   */
  extents: ScrollOverviewReport["markers"] | null;
  /** The frame's height in the scroll content, which the extents are fractions of. */
  frameHeight: () => number;
  /** The document's magnification, which widens its text column. */
  zoom: number;
}

/** Provided by the content surface around the rail it was given. */
export const DiscussionRailHostContext = createContext<DiscussionRailHost | null>(null);

/** The content surface the rail lies in; use inside the rail a content surface shows. */
export function useDiscussionRailHost(): DiscussionRailHost {
  const host = useContext(DiscussionRailHostContext);
  if (host === null) throw new Error("useDiscussionRailHost needs the content surface that shows the rail");
  return host;
}

// The document column of `renderer/hosts/tauri.html`: at most 720 px of text, 64 px of padding at
// the left (the block markers) and 24 to 64 px (5 % of the view) at the right, centred.
const textMeasure = 720;
const leadingPadding = 64;
const trailingPaddingShare = 0.05;
const trailingPaddingLimits = { least: 24, most: 64 };

/**
 * The width between the right edge of the document's text and the right edge of a frame `width`
 * pixels wide, at magnification `zoom`. The magnified document lays out at `width / zoom`.
 */
export function marginRoom(width: number, zoom: number): number {
  if (width <= 0 || zoom <= 0) return 0;
  const layoutWidth = width / zoom;
  const trailing = Math.min(
    trailingPaddingLimits.most,
    Math.max(trailingPaddingLimits.least, layoutWidth * trailingPaddingShare),
  );
  const column = Math.min(layoutWidth, textMeasure + leadingPadding + trailing) * zoom;
  const textRight = (width + column) / 2 - trailing * zoom;
  return Math.max(0, width - textRight);
}

/** The rail's sizes: Swift's thread list is 220 px wide and its overview strip 28 px. */
export const railSizes = {
  /** The widest rail of titled entries. */
  entriesWidth: 220,
  /** The narrowest rail that still shows titles; below it the rail shows markers only. */
  entriesMinimumWidth: 140,
  markersWidth: 24,
  /** The space kept between the text and the rail, and between the rail and the frame's edge. */
  gap: 12,
  /** Two lines: the title, then where the passage is and its state (Swift's rail row). */
  entryHeight: 44,
  markerHeight: 24,
  /** The least space between the text and the rail that has room for the passage bars. */
  extentBarGap: 8,
  /** The space between stacked entries. */
  spacing: 4,
} as const;

/** How the rail is drawn: titled entries in a wide margin, or markers in a narrow one. */
export interface RailLayout {
  mode: "entries" | "markers";
  /** The rail's left edge in the frame. */
  left: number;
  width: number;
  /** The space between the right edge of the text and the rail, where each passage's bar is drawn. */
  gap: number;
}

/**
 * The rail in a frame `width` pixels wide at `zoom`: titled entries when the margin holds the
 * narrowest of them with a gap at both sides, else a column of markers. Neither moves the text.
 */
export function railLayout(width: number, zoom: number): RailLayout {
  const room = marginRoom(width, zoom);
  const textRight = width - room;
  const { gap, entriesWidth, entriesMinimumWidth, markersWidth } = railSizes;
  if (room >= entriesMinimumWidth + 2 * gap) {
    return { mode: "entries", left: textRight + gap, width: Math.min(entriesWidth, room - 2 * gap), gap };
  }
  const markersGap = Math.min(gap, Math.max(0, (room - markersWidth) / 2));
  return { mode: "markers", left: Math.max(0, textRight + markersGap), width: markersWidth, gap: markersGap };
}

/**
 * The tops of entries `height` pixels tall whose blocks start at `anchors` (in document order):
 * each at its block, or below the previous entry with `spacing` when they would overlap, and never
 * above `floor`.
 */
export function stackedTops(
  anchors: readonly number[],
  height: number,
  spacing: number,
  floor: number,
): number[] {
  const tops: number[] = [];
  let next = floor;
  for (const anchor of anchors) {
    const top = Math.max(anchor, next);
    tops.push(top);
    next = top + height + spacing;
  }
  return tops;
}
