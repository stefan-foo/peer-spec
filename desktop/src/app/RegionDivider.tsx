import { type KeyboardEvent, type PointerEvent, type RefObject, useLayoutEffect, useRef } from "react";

import { clampSize, sizeAfterDrag, sizeAfterKey } from "../components/splitMath";

import { type DockEdge, type DockRegion, type SizeLimits } from "./windowLayout";

/** Props of {@link RegionDivider}. */
export interface RegionDividerProps {
  /** Names the region it resizes, for example "Navigator width". */
  label: string;
  /** The region and the physical side it lies on. */
  region: DockRegion;
  side: DockEdge;
  /** The region's size along the resize axis. */
  size: number;
  limits: SizeLimits;
  /** The largest the window lets the region be while the document keeps its room. */
  maximum: number;
  /** The CSS custom property on `target` that overrides the committed size during a drag. */
  property: string;
  target: RefObject<HTMLElement | null>;
  /** Takes the size the drag or key settled on. */
  onCommit: (size: number) => void;
}

interface ResizeDrag {
  pointer: number;
  divider: HTMLDivElement;
  shell: HTMLElement;
  start: number;
  startSize: number;
  size: number;
}

function clearResize(drag: ResizeDrag, property: string) {
  drag.shell.style.removeProperty(property);
  drag.shell.removeAttribute("data-resizing");
  if (drag.divider.hasPointerCapture(drag.pointer)) {
    drag.divider.releasePointerCapture(drag.pointer);
  }
}

/**
 * The divider of a docked or floating region (proposal §7.2): a 1 px line with an 8 px hit area, an ARIA
 * separator. A drag writes the region's size to a CSS custom property on `target` once per
 * animation frame and reports it only when the pointer is released (REQ-098.3), so no React state
 * changes while it moves. Arrow keys move it by the split view's key steps, Home and End go to the limits,
 * Enter and a double-click restore the default size.
 */
export function RegionDivider({
  label,
  region,
  side,
  size,
  limits,
  maximum,
  property,
  target,
  onCommit,
}: RegionDividerProps) {
  const drag = useRef<ResizeDrag | null>(null);
  const frame = useRef<number | null>(null);
  const bottom = side === "bottom";
  // On a small workspace two floating tools can leave less than the preferred minimum.
  const minimum = Math.min(limits.minimum, maximum);
  const direction = side === "left" ? 1 : -1;

  // Closing or reorienting a dock can remove its divider before pointer capture ends.
  useLayoutEffect(
    () => () => {
      if (frame.current !== null) {
        window.cancelAnimationFrame(frame.current);
        frame.current = null;
      }
      const current = drag.current;
      drag.current = null;
      if (current !== null) clearResize(current, property);
    },
    [property],
  );

  const handlePointerDown = (event: PointerEvent<HTMLDivElement>) => {
    const shell = target.current;
    if (event.button !== 0 || drag.current !== null || shell === null) return;
    // The drag must not select text.
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = {
      pointer: event.pointerId,
      divider: event.currentTarget,
      shell,
      start: bottom ? event.clientY : event.clientX,
      startSize: size,
      size,
    };
    shell.setAttribute("data-resizing", side);
  };
  const handlePointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (current?.pointer !== event.pointerId) return;
    current.size = Math.round(
      sizeAfterDrag({
        startSize: current.startSize,
        delta: (bottom ? event.clientY : event.clientX) - current.start,
        direction,
        min: minimum,
        max: maximum,
      }),
    );
    frame.current ??= window.requestAnimationFrame(() => {
      frame.current = null;
      current.shell.style.setProperty(property, `${String(current.size)}px`);
    });
  };
  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (current?.pointer !== event.pointerId) return;
    drag.current = null;
    if (frame.current !== null) {
      window.cancelAnimationFrame(frame.current);
      frame.current = null;
    }
    clearResize(current, property);
    const next = clampSize(current.size, minimum, maximum);
    if (next !== size) onCommit(next);
  };
  // Reset the preferred size even when this window can only display a smaller one.
  const restoreDefaultSize = () => onCommit(limits.default);
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      restoreDefaultSize();
      return;
    }
    const next = sizeAfterKey({
      key: event.key,
      shiftKey: event.shiftKey,
      orientation: bottom ? "vertical" : "horizontal",
      direction,
      size,
      min: minimum,
      max: maximum,
      defaultSize: limits.default,
    });
    if (next === undefined) return;
    event.preventDefault();
    if (next !== size) onCommit(next);
  };

  return (
    <div
      className="region-divider"
      data-region={region}
      data-side={side}
      role="separator"
      aria-orientation={bottom ? "horizontal" : "vertical"}
      aria-label={label}
      aria-valuemin={minimum}
      aria-valuemax={maximum}
      aria-valuenow={size}
      tabIndex={0}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onDoubleClick={restoreDefaultSize}
      onKeyDown={handleKeyDown}
    />
  );
}
