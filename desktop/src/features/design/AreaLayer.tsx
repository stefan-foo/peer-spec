import { type PointerEvent, useRef, useState } from "react";

import type { DrawnBox, FramePoint as Point } from "./designSelection";
import { placed } from "./PlaceOverlay";

/** A drag shorter than this in either direction, in the frame's CSS pixels, is a click and draws no area. */
const minimumAreaSize = 4;

/** The rectangle between two points, in whole CSS pixels. */
function boxBetween(start: Point, end: Point): DrawnBox {
  const left = Math.round(Math.min(start.x, end.x));
  const top = Math.round(Math.min(start.y, end.y));
  return {
    x: left,
    y: top,
    width: Math.round(Math.max(start.x, end.x)) - left,
    height: Math.round(Math.max(start.y, end.y)) - top,
  };
}

/**
 * The Area layer over a canvas's screens (SPEC-024 REQ-236, design §6): it takes the pointer above
 * the frames, so the designs never see the drag, and draws the rectangle being dragged. Releasing
 * reports the area in the layer's CSS pixels, kept inside it. A click without a drag clears the
 * selection as a click on empty space does with Select. The area is drawn by the application,
 * never into a frame (REQ-236.3). On a design, Point draws areas in the frame itself (the probe's
 * `drag`), so the design keeps its wheel and hover.
 */
export function AreaLayer({
  scale,
  width,
  height,
  onDrawn,
  onClear,
}: {
  /** The frame's scale: the layer's pixels are the frame's CSS pixels times it. */
  scale: number;
  /** The frame's CSS size, which an area stays inside. */
  width: number;
  height: number;
  /** An area was drawn (`shift`: Shift was held when it was released). */
  onDrawn: (box: DrawnBox, shift: boolean) => void;
  /** A click without a drag. */
  onClear: (shift: boolean) => void;
}) {
  // The gesture lives in a ref, so a press and a release that arrive before a render (a quick
  // click) still end it; the state only draws the rectangle being dragged.
  const gesture = useRef<{ pointer: number; start: Point; end: Point } | null>(null);
  const [drag, setDrag] = useState<{ pointer: number; start: Point; end: Point } | null>(null);

  const pointOf = (event: PointerEvent<HTMLDivElement>): Point => {
    const rect = event.currentTarget.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(width, (event.clientX - rect.left) / scale)),
      y: Math.max(0, Math.min(height, (event.clientY - rect.top) / scale)),
    };
  };

  return (
    <div
      className="design-area-layer"
      onPointerDown={(event) => {
        if (event.button !== 0 || gesture.current !== null) return;
        // The focus stays in the application, where the tool keys act.
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        const start = pointOf(event);
        gesture.current = { pointer: event.pointerId, start, end: start };
        setDrag(gesture.current);
      }}
      onPointerMove={(event) => {
        const current = gesture.current;
        if (current?.pointer !== event.pointerId) return;
        gesture.current = { ...current, end: pointOf(event) };
        setDrag(gesture.current);
      }}
      onPointerUp={(event) => {
        const current = gesture.current;
        if (current?.pointer !== event.pointerId) return;
        const box = boxBetween(current.start, pointOf(event));
        gesture.current = null;
        setDrag(null);
        if (box.width >= minimumAreaSize && box.height >= minimumAreaSize) onDrawn(box, event.shiftKey);
        else onClear(event.shiftKey);
      }}
      onPointerCancel={() => {
        gesture.current = null;
        setDrag(null);
      }}
    >
      {drag !== null && (
        <div className="design-mark" data-kind="drawing" data-area style={placed(boxBetween(drag.start, drag.end), scale)} />
      )}
    </div>
  );
}
