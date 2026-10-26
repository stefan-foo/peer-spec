import type { CanvasNode, CanvasSide, DesignBounds } from "../../generated/bindings";

/**
 * The geometry of the canvas view (SPEC-024 REQ-232, design §20): the stage transform, fitting and
 * zooming, which screens run live, and the steps' paths. Canvas coordinates are the file's CSS
 * pixels; screen coordinates are CSS pixels from the stage's top-left corner.
 */

/** A rectangle in canvas or screen coordinates. */
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A point in canvas or screen coordinates. */
export interface Point {
  x: number;
  y: number;
}

/** Where the canvas is drawn: a canvas point `p` is at `p × scale + (x, y)` on screen. */
export interface StageTransform {
  x: number;
  y: number;
  scale: number;
}

/** The size of the stage in CSS pixels. */
export interface Room {
  width: number;
  height: number;
}

/** The zoom range of the canvas (REQ-232.2): 6 % to 200 %. */
export const canvasZoomLimits = { minimum: 0.06, maximum: 2 } as const;

/** The levels the zoom buttons step through. */
const zoomSteps = [0.06, 0.1, 0.25, 0.5, 0.75, 1, 1.5, 2] as const;

/** The space Fit leaves around the canvas, in CSS pixels. */
const fitPadding = 48;

/** A screen runs live from this on-screen width, in CSS pixels (design §20). */
export const readableWidth = 160;

/** Most screens that run live at once (REQ-232.3, D41). */
export const maximumLiveScreens = 12;

export function clampScale(scale: number): number {
  return Math.min(canvasZoomLimits.maximum, Math.max(canvasZoomLimits.minimum, scale));
}

/** The next zoom level above (`1`) or below (`-1`) `scale`. */
export function steppedScale(scale: number, direction: 1 | -1): number {
  const epsilon = 0.001;
  const next =
    direction === 1
      ? zoomSteps.find((step) => step > scale + epsilon)
      : [...zoomSteps].reverse().find((step) => step < scale - epsilon);
  return next ?? (direction === 1 ? canvasZoomLimits.maximum : canvasZoomLimits.minimum);
}

/** `transform` zoomed to `scale` (clamped) with the screen point `anchor` staying where it is. */
export function zoomedAround(transform: StageTransform, scale: number, anchor: Point): StageTransform {
  const next = clampScale(scale);
  const ratio = next / transform.scale;
  return {
    scale: next,
    x: anchor.x - (anchor.x - transform.x) * ratio,
    y: anchor.y - (anchor.y - transform.y) * ratio,
  };
}

/** The smallest box holding every box of `boxes`, or `null` for none. */
export function boundsOf(boxes: readonly Box[]): Box | null {
  if (boxes.length === 0) return null;
  const left = Math.min(...boxes.map((box) => box.x));
  const top = Math.min(...boxes.map((box) => box.y));
  const right = Math.max(...boxes.map((box) => box.x + box.width));
  const bottom = Math.max(...boxes.map((box) => box.y + box.height));
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/** The transform that shows all of `box` centred in `room`, at most at actual size. */
export function fitted(box: Box, room: Room): StageTransform {
  const width = Math.max(1, room.width - 2 * fitPadding);
  const height = Math.max(1, room.height - 2 * fitPadding);
  const scale = clampScale(Math.min(width / Math.max(1, box.width), height / Math.max(1, box.height), 1));
  return {
    scale,
    x: room.width / 2 - (box.x + box.width / 2) * scale,
    y: room.height / 2 - (box.y + box.height / 2) * scale,
  };
}

/** `box` in screen coordinates. */
export function onScreen(box: Box, transform: StageTransform): Box {
  return {
    x: box.x * transform.scale + transform.x,
    y: box.y * transform.scale + transform.y,
    width: box.width * transform.scale,
    height: box.height * transform.scale,
  };
}

function intersects(a: Box, b: Box): boolean {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

/**
 * The screens of `candidates` that run live (design §20): drawn at least {@link readableWidth}
 * wide and within one stage size of the stage on every side, nearest the stage's centre first, at
 * most {@link maximumLiveScreens}.
 */
export function liveScreens(
  candidates: readonly { id: string; box: Box }[],
  transform: StageTransform,
  room: Room,
): Set<string> {
  const near: Box = { x: -room.width, y: -room.height, width: room.width * 3, height: room.height * 3 };
  const centre = { x: room.width / 2, y: room.height / 2 };
  const chosen = candidates
    .map(({ id, box }) => ({ id, shown: onScreen(box, transform) }))
    .filter(({ shown }) => shown.width >= readableWidth && intersects(shown, near))
    .map(({ id, shown }) => ({
      id,
      distance: Math.hypot(shown.x + shown.width / 2 - centre.x, shown.y + shown.height / 2 - centre.y),
    }))
    .sort((a, b) => a.distance - b.distance)
    .slice(0, maximumLiveScreens);
  return new Set(chosen.map(({ id }) => id));
}

/** The middle of `side` of `box`. */
export function sidePoint(box: Box, side: CanvasSide): Point {
  switch (side) {
    case "top":
      return { x: box.x + box.width / 2, y: box.y };
    case "right":
      return { x: box.x + box.width, y: box.y + box.height / 2 };
    case "bottom":
      return { x: box.x + box.width / 2, y: box.y + box.height };
    case "left":
      return { x: box.x, y: box.y + box.height / 2 };
  }
}

/** The side of `from` that faces `to`, for a step whose file names no side. */
export function facingSide(from: Box, to: Box): CanvasSide {
  const dx = to.x + to.width / 2 - (from.x + from.width / 2);
  const dy = to.y + to.height / 2 - (from.y + from.height / 2);
  if (Math.abs(dx) >= Math.abs(dy)) return dx >= 0 ? "right" : "left";
  return dy >= 0 ? "bottom" : "top";
}

function outward(side: CanvasSide): Point {
  switch (side) {
    case "top":
      return { x: 0, y: -1 };
    case "right":
      return { x: 1, y: 0 };
    case "bottom":
      return { x: 0, y: 1 };
    case "left":
      return { x: -1, y: 0 };
  }
}

/** A step drawn on screen: one cubic curve, the point its label sits at and its arrowhead. */
export interface StepCurve {
  path: string;
  middle: Point;
  arrow: string;
  length: number;
}

/**
 * The curve from `start` leaving through `startSide` to `end` entering through `endSide`, in screen
 * coordinates, with an arrowhead of constant size at its end (design §20).
 */
export function stepCurve(start: Point, startSide: CanvasSide, end: Point, endSide: CanvasSide): StepCurve {
  const length = Math.hypot(end.x - start.x, end.y - start.y);
  const reach = Math.max(24, length * 0.4);
  const out = outward(startSide);
  const into = outward(endSide);
  const c1 = { x: start.x + out.x * reach, y: start.y + out.y * reach };
  const c2 = { x: end.x + into.x * reach, y: end.y + into.y * reach };
  const middle = {
    x: 0.125 * start.x + 0.375 * c1.x + 0.375 * c2.x + 0.125 * end.x,
    y: 0.125 * start.y + 0.375 * c1.y + 0.375 * c2.y + 0.125 * end.y,
  };
  const size = 7;
  // The arrowhead points into the target, against its side's outward direction.
  const back = { x: into.x * size, y: into.y * size };
  const across = { x: -into.y * size * 0.6, y: into.x * size * 0.6 };
  const arrow = [
    `M ${String(end.x)} ${String(end.y)}`,
    `L ${String(end.x + back.x + across.x)} ${String(end.y + back.y + across.y)}`,
    `L ${String(end.x + back.x - across.x)} ${String(end.y + back.y - across.y)}`,
    "Z",
  ].join(" ");
  const path = `M ${String(start.x)} ${String(start.y)} C ${String(c1.x)} ${String(c1.y)}, ${String(c2.x)} ${String(c2.y)}, ${String(end.x + back.x)} ${String(end.y + back.y)}`;
  return { path, middle, arrow, length };
}

/** The box of a node in canvas coordinates. */
export function nodeBox(node: CanvasNode): Box {
  return { x: node.x, y: node.y, width: node.width, height: node.height };
}

/**
 * The box a step's start element reported, in canvas coordinates, kept within its screen; `null`
 * when the report has no box or the element lies outside the screen's frame (scrolled out).
 */
export function startElementBox(screen: Box, bounds: DesignBounds): Box | null {
  const { x, y, width, height } = bounds;
  if (x === null || y === null || width === null || height === null) return null;
  const left = Math.max(0, x);
  const top = Math.max(0, y);
  const right = Math.min(screen.width, x + width);
  const bottom = Math.min(screen.height, y + height);
  if (right <= left || bottom <= top) return null;
  return { x: screen.x + left, y: screen.y + top, width: right - left, height: bottom - top };
}
