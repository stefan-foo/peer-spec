/**
 * Where a side chat is shown and how big it is (SPEC-033 REQ-254): a small floating card beside the
 * discussions panel or over a discussion window, a column in the margin of the expanded browser, or,
 * where neither fits, the side chat in place of its parent. These are the pure decisions; the layout
 * measures the areas and draws the result.
 */

/** A side chat's size in CSS pixels. */
export interface SideChatSize {
  width: number;
  height: number;
}

/** The size of the first side chat on a device (REQ-254.1), as the core keeps it (`preferences.rs`). */
export const defaultSideChatSize: SideChatSize = { width: 320, height: 480 };

/** The smallest card; where it cannot fit at this size the side chat is stacked. */
export const minimumSideChatSize: SideChatSize = { width: 280, height: 320 };

/** The largest size the core saves (`SIDE_CHAT_WIDTH`, `SIDE_CHAT_HEIGHT`); the room shown in limits it further. */
export const maximumSideChatSize: SideChatSize = { width: 960, height: 1600 };

/** Room between a card and the discussions panel it floats beside. */
export const cardPanelGap = 8;

/** Room between a card and the edges of a discussion window, and above a card (REQ-254.1). */
export const cardInset = 12;

/** The narrowest reading column the expanded browser keeps beside a side chat column. */
export const minimumReadingWidth = 360;

/** The parent thread's side gutter in the expanded browser (the thread's own minimum). */
const readingGutter = 16;

/** The part of a discussion window's parent thread that stays uncovered by the card at least. */
export const minimumUncoveredParentWidth = 200;

/** Where a side chat is shown, by the window around it. */
export type SideChatHost =
  /** Beside the discussions panel, over the document. */
  | "panel"
  /** Over the right part of a discussion window. */
  | "window"
  /** In the margin of the expanded discussion browser. */
  | "browser";

/** How a side chat is shown. */
export type SideChatForm = "card" | "column" | "stacked";

/** A width and height of an area in CSS pixels. */
export interface Area {
  width: number;
  height: number;
}

/**
 * The largest a card can be in `area`: no taller than its height less the insets above and below it
 * (REQ-254.1), nor wider than its width less the same insets, and never below the minimum.
 */
export function largestSideChatSize(area: Area): SideChatSize {
  return {
    width: Math.max(minimumSideChatSize.width, area.width - 2 * cardInset),
    height: Math.max(minimumSideChatSize.height, area.height - 2 * cardInset),
  };
}

/** `size` kept within what the card can be in `area`: at least the minimum, at most {@link largestSideChatSize}. */
export function clampSideChatSize(size: SideChatSize, area: Area): SideChatSize {
  const largest = largestSideChatSize(area);
  return {
    width: Math.round(Math.min(largest.width, Math.max(minimumSideChatSize.width, size.width))),
    height: Math.round(Math.min(largest.height, Math.max(minimumSideChatSize.height, size.height))),
  };
}

/**
 * Whether a card at its minimum size fits without covering the whole parent. `area` is the room
 * for it: beside the panel, the part of the window left of the panel (the card covers only the
 * document); in a discussion window, the whole window, which must leave part of the parent
 * uncovered.
 */
export function cardFits(host: "panel" | "window", area: Area): boolean {
  const needsHeight = minimumSideChatSize.height + cardInset;
  if (host === "panel") {
    return area.width >= minimumSideChatSize.width + cardPanelGap + cardInset && area.height >= needsHeight;
  }
  return (
    area.width >= minimumSideChatSize.width + cardInset + minimumUncoveredParentWidth &&
    area.height >= needsHeight + cardInset
  );
}

/** What the expanded browser does with its thread region for a side chat column of `columnWidth`. */
export type BrowserColumns =
  /** The column does not fit beside a reading column of at least the minimum width. */
  | { fits: false }
  | {
      fits: true;
      /**
       * Room to take off the end of the parent thread. 0 while the margin right of its centred reading
       * column holds the side chat; the column's width otherwise, which moves the reading column
       * left and then narrows it.
       */
      parentPaddingEnd: number;
    };

/**
 * The expanded browser's thread region of `regionWidth` holds the reading column (`readingWidth`,
 * centred) and a side chat column of `columnWidth` at its end (REQ-254.1). The column takes the
 * margin of the centred reading column when it is wide enough; otherwise the reading column moves
 * left and then narrows, down to its minimum, before the side chat is stacked instead.
 */
export function browserColumns(
  regionWidth: number,
  readingWidth: number,
  columnWidth: number,
): BrowserColumns {
  if (regionWidth - columnWidth < minimumReadingWidth + 2 * readingGutter) return { fits: false };
  const margin = (regionWidth - readingWidth) / 2;
  return { fits: true, parentPaddingEnd: margin >= columnWidth ? 0 : columnWidth };
}

/** The widest the side chat column can be in a region of `regionWidth` before the reading column loses its minimum. */
export function maximumColumnWidth(regionWidth: number): number {
  return Math.max(minimumSideChatSize.width, regionWidth - minimumReadingWidth - 2 * readingGutter);
}

/** `size` within what the core saves: between the minimum and the maximum, in whole pixels. */
export function savedSideChatSize(size: SideChatSize): SideChatSize {
  const within = (value: number, minimum: number, maximum: number): number =>
    Math.round(Math.min(maximum, Math.max(minimum, value)));
  return {
    width: within(size.width, minimumSideChatSize.width, maximumSideChatSize.width),
    height: within(size.height, minimumSideChatSize.height, maximumSideChatSize.height),
  };
}
