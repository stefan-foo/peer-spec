import { useCallback, useEffect, useRef } from "react";

import { Icon, IconButton } from "../components";
import { type RegionPlacement, oppositeSide } from "./windowLayout";

/** A click or keyboard activation swaps edges. A drag carries the region to the chosen side. */
export function RegionMoveButton({
  region,
  side,
  onMove,
}: RegionPlacement & { region: "navigator" | "panel" }) {
  const drag = useRef<{
    pointer: number;
    element: HTMLElement;
    container: HTMLElement;
    start: number;
    minimum: number;
    maximum: number;
    midpoint: number;
  } | null>(null);
  const opposite = oppositeSide(side);
  const name = region === "navigator" ? "projects" : "discussions";
  const endDrag = useCallback(() => {
    const current = drag.current;
    if (current === null) return;
    current.element.style.removeProperty("translate");
    current.element.removeAttribute("data-dragging-region");
    current.container.removeAttribute("data-moving-region");
    drag.current = null;
  }, []);
  useEffect(() => endDrag, [endDrag]);

  return (
    <IconButton
      size="small"
      label={`Move ${name} ${opposite}`}
      icon={<Icon name={opposite === "left" ? "sidebar" : "panel"} />}
      data-region-move={region}
      onClick={(event) => {
        // Pointer activations settle in pointerup. Keyboard and assistive technology click here.
        if (event.detail === 0) onMove(opposite);
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current !== null) return;
        const element = event.currentTarget.closest<HTMLElement>(`#shell-${region}`);
        const container = element?.parentElement;
        if (element == null || container == null) return;
        const bounds = container.getBoundingClientRect();
        const rect = element.getBoundingClientRect();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = {
          pointer: event.pointerId,
          element,
          container,
          start: event.clientX,
          minimum: bounds.left - rect.left,
          maximum: bounds.right - rect.right,
          midpoint: (bounds.left + bounds.right) / 2,
        };
        // Keep CEF from routing a release over an embedded frame into that frame.
        container.setAttribute("data-moving-region", "");
        element.setAttribute("data-dragging-region", "");
      }}
      onPointerMove={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const offset = Math.max(current.minimum, Math.min(current.maximum, event.clientX - current.start));
        current.element.style.translate = `${String(offset)}px`;
      }}
      onPointerUp={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const droppedSide = event.clientX < current.midpoint ? "left" : "right";
        const next = Math.abs(event.clientX - current.start) < 4 ? opposite : droppedSide;
        // The layout measures the dragged region here to start its animation at the drop.
        onMove(next);
        endDrag();
      }}
      onLostPointerCapture={(event) => {
        if (drag.current?.pointer === event.pointerId) endDrag();
      }}
    />
  );
}
