/**
 * Where the open discussion's source block is in the content frame's document, and where a card
 * hanging under that block goes (`conversations-review.md` section 4). The renderer reports the
 * block's rectangle while the block's discussion is focused (`focusedDiscussionPlacement`,
 * `inlineGeometry`) when the frame's layout changes or the frame scrolls. Vertical scrolling is
 * the content surface's: the card lies in its scroll container beside the frame, which is sized to
 * its document (`hostScrolling.ts`), so it scrolls with the block and no report is needed. The
 * frame still scrolls horizontally when its document is wider than it, which moves the block
 * within the frame; the frame's client coordinates are therefore the card's. This file holds the
 * arithmetic and the hand-off, not the card.
 */
import { createContext, useContext } from "react";

/** A rectangle in the frame's client CSS pixels, which are those of the surface's scroll content. */
export interface BlockRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** One report of the focused discussion's block. */
export interface BlockPlacement {
  /** The discussion the renderer placed. */
  markerId: string;
  /** Every discussion on the same block, in the renderer's order. */
  markerIds: readonly string[];
  /** Counts the renderer's reports; a lower number than one already seen is stale. */
  sequence: number;
  /** The block, or `null` when the renderer cannot place the discussion on the shown document. */
  block: BlockRect | null;
  /** The frame's size, which is the document's: the card is as wide as the frame's right edge allows. */
  frame: { width: number; height: number };
}

/** The gap between a block's bottom edge and its card. */
const cardGap = 8;
/** The card's width before the person resizes it, and the least a resize leaves it. */
export const defaultCardWidth = 440;
export const minimumCardWidth = 420;
/** The card never reaches closer than this to the frame's right edge. */
const edgeMargin = 8;

function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

function finite(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/**
 * The placement a `focusedDiscussionPlacement` payload carries, or `null` when it is not one. The
 * core has checked the payload against the protocol's schema; this reads it into numbers.
 */
export function parseBlockPlacement(payload: unknown): BlockPlacement | null {
  const markerId = field(payload, "markerID");
  const markerIds = field(payload, "markerIDs");
  const sequence = finite(field(payload, "sequence"));
  if (
    typeof markerId !== "string" ||
    sequence === null ||
    !Array.isArray(markerIds) ||
    !markerIds.every((id): id is string => typeof id === "string")
  ) {
    return null;
  }
  // The frame's own scroll offset is horizontal only (`scrollY` stays 0 under host scrolling).
  const geometry = field(payload, "inlineGeometry");
  const documentX = finite(field(geometry, "documentX"));
  const documentY = finite(field(geometry, "documentY"));
  const scrollX = finite(field(geometry, "scrollX"));
  const scrollY = finite(field(geometry, "scrollY"));
  const width = finite(field(geometry, "documentWidth"));
  const height = finite(field(geometry, "documentHeight"));
  const frameWidth = finite(field(geometry, "viewportWidth"));
  const frameHeight = finite(field(geometry, "viewportHeight"));
  if (
    documentX === null ||
    documentY === null ||
    scrollX === null ||
    scrollY === null ||
    width === null ||
    height === null ||
    frameWidth === null ||
    frameHeight === null
  ) {
    return { markerId, markerIds, sequence, block: null, frame: { width: 0, height: 0 } };
  }
  return {
    markerId,
    markerIds,
    sequence,
    block: { left: documentX - scrollX, top: documentY - scrollY, width, height },
    frame: { width: frameWidth, height: frameHeight },
  };
}

/** Where a card goes in the surface's scroll content, and whether it has a block to hang under. */
export interface CardFrame {
  left: number;
  top: number;
  width: number;
  placed: boolean;
}

/**
 * The card under `placement`'s block: its left edge at the block's, `cardGap` below the block's
 * bottom edge, as wide as `preferredWidth` (or the default) allows before the frame's right edge.
 * The scroll container clips it, so scrolling carries it away with its block.
 */
export function cardFrame(placement: BlockPlacement, preferredWidth: number | null): CardFrame {
  const { block, frame } = placement;
  if (block === null) return { left: 0, top: 0, width: preferredWidth ?? defaultCardWidth, placed: false };
  const left = block.left;
  const top = block.top + block.height + cardGap;
  const width = Math.min(availableWidth(left, frame.width), preferredWidth ?? defaultCardWidth);
  return { left, top, width, placed: true };
}

function availableWidth(left: number, frameWidth: number): number {
  return Math.max(0, frameWidth - left - edgeMargin);
}

/** The widest the card can be beside its block: the frame's right edge less the margin. */
export function maximumCardWidth(placement: BlockPlacement): number {
  return availableWidth(placement.block?.left ?? 0, placement.frame.width);
}

/** The width after the person drags or nudges the card's edge by `delta` pixels. */
export function resizedCardWidth(placement: BlockPlacement, currentWidth: number, delta: number): number {
  const available = maximumCardWidth(placement);
  return Math.min(available, Math.max(Math.min(minimumCardWidth, available), currentWidth + delta));
}

/**
 * The latest placement of the focused discussion, handed from the content surface to a card
 * without rendering anything: the card subscribes and moves its element itself. A report
 * older than one already seen (checking a message is asynchronous, so reports can arrive out of
 * order) is dropped.
 */
export class PlacementFeed {
  private current: BlockPlacement | null = null;
  private readonly listeners = new Set<(placement: BlockPlacement | null) => void>();

  /** The newest placement, or `null` before the first report of the focused discussion. */
  get latest(): BlockPlacement | null {
    return this.current;
  }

  /** Takes a report; `false` when it was stale and dropped. */
  publish(placement: BlockPlacement): boolean {
    if (this.current !== null && placement.sequence <= this.current.sequence) return false;
    this.current = placement;
    this.listeners.forEach((listener) => {
      listener(placement);
    });
    return true;
  }

  /** Forgets the placement: another document or discussion is focused. */
  clear(): void {
    this.current = null;
    this.listeners.forEach((listener) => {
      listener(null);
    });
  }

  /** Calls `listener` with every new placement until the returned function is called. */
  subscribe(listener: (placement: BlockPlacement | null) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }
}

/** What a card hanging under a focused block can ask of the content surface that shows the block. */
export interface BlockCardHost {
  placement: PlacementFeed;
  /** Scrolls the surface, once as the card opens, so that a card of this height under its block is in view. */
  reveal: (height: number) => void;
  /** Gives keyboard focus back to the block's marker in the document. */
  focusMarker: () => void;
  /**
   * Starts a discussion on the focused block, as the block's own control does: the renderer
   * answers with the block's selection, which arrives like any other start from that control.
   */
  startOnFocusedBlock: () => void;
}

/** Provided by the content surface around the card it was given. */
export const BlockCardHostContext = createContext<BlockCardHost | null>(null);

/** The content surface a card hangs in; use inside the card a content surface shows. */
export function useBlockCardHost(): BlockCardHost {
  const host = useContext(BlockCardHostContext);
  if (host === null) throw new Error("useBlockCardHost needs the content surface that shows the card");
  return host;
}
