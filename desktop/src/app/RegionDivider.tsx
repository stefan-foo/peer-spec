import { type KeyboardEvent, type PointerEvent, type RefObject, useEffect, useRef } from "react";

import type { WidthLimits } from "./windowLayout";

/** How far an arrow key moves a divider; Shift moves it four times as far (proposal §7.2). */
const keyStep = 8;
const largeKeyStep = 32;

/** Props of {@link RegionDivider}. */
export interface RegionDividerProps {
  /** Names the region it resizes, for example "Navigator width". */
  label: string;
  /** Which side of the divider the region lies on: dragging toward the document narrows it. */
  side: "start" | "end";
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
 * changes while it moves. Arrow keys move it 8 px (Shift: 32 px), Home and End go to the limits,
 * Enter and a double-click restore the default width.
 */
export function RegionDivider({
  label,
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
  const clamp = (value: number) => Math.round(Math.min(maximum, Math.max(limits.minimum, value)));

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
    const moved = event.clientX - current.startX;
    current.width = clamp(current.startWidth + (side === "start" ? moved : -moved));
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
    const step = event.shiftKey ? largeKeyStep : keyStep;
    const toward = side === "start" ? 1 : -1;
    let next: number | null = null;
    if (event.key === "ArrowRight") next = width + step * toward;
    else if (event.key === "ArrowLeft") next = width - step * toward;
    else if (event.key === "Home") next = limits.minimum;
    else if (event.key === "End") next = maximum;
    else if (event.key === "Enter") next = limits.default;
    if (next === null) return;
    event.preventDefault();
    const clamped = clamp(next);
    if (clamped !== width) onCommit(clamped);
  };

  return (
    <div
      className="region-divider"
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
        const restored = clamp(limits.default);
        if (restored !== width) onCommit(restored);
      }}
      onKeyDown={handleKeyDown}
    />
  );
}
