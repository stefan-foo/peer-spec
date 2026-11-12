import { type KeyboardEvent, type PointerEvent, type RefObject, useEffect, useRef } from "react";

import { sizeAfterDrag, sizeAfterKey } from "../components/splitMath";

import { type DockRegion, type RegionSide, type WidthLimits, clampWidth } from "./windowLayout";

/** Props of {@link RegionDivider}. */
export interface RegionDividerProps {
  /** Names the region it resizes, for example "Navigator width". */
  label: string;
  /** The region and the physical side it lies on. */
  region: DockRegion;
  side: RegionSide;
  /** The region's width now. */
  width: number;
  limits: WidthLimits;
  /** The widest the window lets the region be while the document keeps its minimum. */
  maximum: number;
  /** The CSS custom property on `target` that lays the region out, written while dragging. */
  property: string;
  target: RefObject<HTMLElement | null>;
  /** Takes the width the drag or key settled on. */
  onCommit: (width: number) => void;
}

/**
 * The divider of a pinned side region (proposal §7.2): a 1 px line with an 8 px hit area, an ARIA
 * separator. A drag writes the region's width to a CSS custom property on `target` once per
 * animation frame and reports it only when the pointer is released (REQ-098.3), so no React state
 * changes while it moves. Arrow keys move it by the split view's key steps, Home and End go to the limits,
 * Enter and a double-click restore the default width.
 */
export function RegionDivider({
  label,
  region,
  side,
  width,
  limits,
  maximum,
  property,
  target,
  onCommit,
}: RegionDividerProps) {
  const drag = useRef<{ startX: number; startWidth: number; width: number } | null>(null);
  const frame = useRef<number | null>(null);
  const direction = side === "left" ? 1 : -1;

  useEffect(
    () => () => {
      if (frame.current !== null) window.cancelAnimationFrame(frame.current);
    },
    [],
  );

  const write = () => {
    frame.current = null;
    const current = drag.current;
    if (current !== null) target.current?.style.setProperty(property, `${String(current.width)}px`);
  };

  const handlePointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // The drag must not select text.
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { startX: event.clientX, startWidth: width, width };
    target.current?.setAttribute("data-resizing", "");
  };
  const handlePointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (current === null) return;
    current.width = Math.round(
      sizeAfterDrag({
        startSize: current.startWidth,
        delta: event.clientX - current.startX,
        direction,
        min: limits.minimum,
        max: maximum,
      }),
    );
    frame.current ??= window.requestAnimationFrame(write);
  };
  const endDrag = () => {
    const current = drag.current;
    if (current === null) return;
    drag.current = null;
    if (frame.current !== null) {
      window.cancelAnimationFrame(frame.current);
      frame.current = null;
    }
    target.current?.removeAttribute("data-resizing");
    target.current?.style.setProperty(property, `${String(current.width)}px`);
    if (current.width !== width) onCommit(current.width);
  };
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const next = sizeAfterKey({
      key: event.key,
      shiftKey: event.shiftKey,
      orientation: "horizontal",
      direction,
      size: width,
      min: limits.minimum,
      max: maximum,
      defaultSize: limits.default,
    });
    if (next === undefined) return;
    event.preventDefault();
    if (next !== width) onCommit(next);
  };

  return (
    <div
      className="region-divider"
      data-region={region}
      data-side={side}
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={limits.minimum}
      aria-valuemax={maximum}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onDoubleClick={() => {
        const restored = clampWidth(limits.default, { ...limits, maximum });
        if (restored !== width) onCommit(restored);
      }}
      onKeyDown={handleKeyDown}
    />
  );
}
