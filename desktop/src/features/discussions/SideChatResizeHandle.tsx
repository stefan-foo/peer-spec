import { type KeyboardEvent, type PointerEvent, type ReactElement, type RefObject, useRef } from "react";
import type { RegionSide } from "../../app/windowLayout";

/** How far an arrow key moves the edge. */
const keyStep = 16;

/**
 * The edge of a side chat that resizes it (SPEC-033 REQ-254.1): the outer edge changes the width, the
 * top edge the height; both grow away from the panel. A drag writes
 * the size to a CSS custom property on `target` once per animation frame and reports it only when the
 * pointer is released, so no state changes while it moves (the saved size is written once). Arrow keys
 * move the edge, and Home and End go to its limits.
 */
export function SideChatResizeHandle({
  edge,
  outward = "left",
  label,
  value,
  minimum,
  maximum,
  property,
  target,
  onCommit,
}: {
  edge: "outer" | "top";
  outward?: RegionSide;
  label: string;
  /** The size along the edge's axis now. */
  value: number;
  minimum: number;
  maximum: number;
  /** The custom property on `target` that lays the side chat out along this axis. */
  property: string;
  target: RefObject<HTMLElement | null>;
  onCommit: (size: number) => void;
}): ReactElement {
  const drag = useRef<{ start: number; startSize: number; size: number } | null>(null);
  const frame = useRef<number | null>(null);
  const clamp = (size: number): number => Math.round(Math.min(maximum, Math.max(minimum, size)));
  const coordinate = (event: { clientX: number; clientY: number }): number =>
    edge === "outer" ? event.clientX : event.clientY;
  const growsRight = edge === "outer" && outward === "right";

  const write = (): void => {
    frame.current = null;
    if (drag.current !== null) target.current?.style.setProperty(property, `${String(drag.current.size)}px`);
  };
  const end = (): void => {
    const current = drag.current;
    if (current === null) return;
    drag.current = null;
    if (frame.current !== null) {
      window.cancelAnimationFrame(frame.current);
      frame.current = null;
    }
    target.current?.removeAttribute("data-resizing");
    target.current?.style.setProperty(property, `${String(current.size)}px`);
    if (current.size !== value) onCommit(current.size);
  };
  const onPointerDown = (event: PointerEvent<HTMLDivElement>): void => {
    if (event.button !== 0) return;
    // The drag must not select text.
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { start: coordinate(event), startSize: value, size: value };
    target.current?.setAttribute("data-resizing", "");
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    const current = drag.current;
    if (current === null) return;
    const delta = coordinate(event) - current.start;
    current.size = clamp(current.startSize + (growsRight ? delta : -delta));
    frame.current ??= window.requestAnimationFrame(write);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    const grow = edge === "top" ? "ArrowUp" : growsRight ? "ArrowRight" : "ArrowLeft";
    const shrink = edge === "top" ? "ArrowDown" : growsRight ? "ArrowLeft" : "ArrowRight";
    const next =
      event.key === grow
        ? value + keyStep
        : event.key === shrink
          ? value - keyStep
          : event.key === "Home"
            ? minimum
            : event.key === "End"
              ? maximum
              : null;
    if (next === null) return;
    event.preventDefault();
    const size = clamp(next);
    if (size !== value) onCommit(size);
  };

  return (
    <div
      className="side-chat-handle"
      data-edge={edge}
      data-outward={edge === "outer" ? outward : undefined}
      role="separator"
      aria-orientation={edge === "outer" ? "vertical" : "horizontal"}
      aria-label={label}
      aria-valuemin={minimum}
      aria-valuemax={maximum}
      aria-valuenow={value}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={end}
      onPointerCancel={end}
      onKeyDown={onKeyDown}
    />
  );
}
