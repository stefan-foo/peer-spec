import { type PointerEvent, useState } from "react";

import type { DrawnBox } from "./designSelection";
import { placed } from "./PlaceOverlay";

/** A drag shorter than this in either direction, in the frame's CSS pixels, is a click and draws no area. */
const minimumAreaSize = 4;

/** A point in the frame's CSS pixels. */
interface Point {
  x: number;
  y: number;
}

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
 * The Area tool's layer over the design's frame (SPEC-024 REQ-236, design §6): it takes the pointer
 * above the frame (the frame holds the `inert` tool meanwhile), so the design never sees the drag,
 * and draws the rectangle being dragged. Releasing reports the area in the frame's CSS pixels,
 * kept inside the frame; a click without a drag clears the selection, as a click on empty space
 * does with Select. The area is drawn by the application, never into the frame (REQ-236.3).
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
        if (event.button !== 0 || drag !== null) return;
        // The focus stays in the application, where the tool keys act.
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        const start = pointOf(event);
        setDrag({ pointer: event.pointerId, start, end: start });
      }}
      onPointerMove={(event) => {
        if (drag?.pointer !== event.pointerId) return;
        const end = pointOf(event);
        setDrag({ ...drag, end });
      }}
      onPointerUp={(event) => {
        if (drag?.pointer !== event.pointerId) return;
        const box = boxBetween(drag.start, pointOf(event));
        setDrag(null);
        if (box.width < minimumAreaSize || box.height < minimumAreaSize) onClear(event.shiftKey);
        else onDrawn(box, event.shiftKey);
      }}
      onPointerCancel={() => {
        setDrag(null);
      }}
    >
      {drag !== null && (
        <div className="design-mark" data-kind="drawing" data-area style={placed(boxBetween(drag.start, drag.end), scale)} />
      )}
    </div>
  );
}
