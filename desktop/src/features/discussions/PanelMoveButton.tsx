import { useCallback, useEffect, useRef } from "react";

import type { PanelSide } from "../../app/windowLayout";
import { Icon, IconButton } from "../../components";

/** A click or keyboard activation swaps edges. A drag carries the panel to the chosen side. */
export function PanelMoveButton({ side, onMove }: { side: PanelSide; onMove: (side: PanelSide) => void }) {
  const drag = useRef<{
    pointer: number;
    panel: HTMLElement;
    body: HTMLElement;
    start: number;
    minimum: number;
    maximum: number;
    midpoint: number;
  } | null>(null);
  const opposite = side === "left" ? "right" : "left";
  const endDrag = useCallback(() => {
    const current = drag.current;
    if (current === null) return;
    current.panel.style.removeProperty("translate");
    current.body.removeAttribute("data-moving-panel");
    drag.current = null;
  }, []);
  useEffect(() => endDrag, [endDrag]);

  return (
    <IconButton
      size="small"
      label={`Move discussions ${opposite}`}
      icon={<Icon name={opposite === "left" ? "sidebar" : "panel"} />}
      data-panel-move
      onClick={(event) => {
        // Pointer activations settle in pointerup. Keyboard and assistive technology click here.
        if (event.detail === 0) onMove(opposite);
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current !== null) return;
        const panel = event.currentTarget.closest<HTMLElement>(".shell-panel");
        const body = panel?.parentElement;
        if (panel == null || body == null) return;
        const bounds = body.getBoundingClientRect();
        const rect = panel.getBoundingClientRect();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = {
          pointer: event.pointerId,
          panel,
          body,
          start: event.clientX,
          minimum: bounds.left - rect.left,
          maximum: bounds.right - rect.right,
          midpoint: (bounds.left + bounds.right) / 2,
        };
        // Keep CEF from routing a release over the cross-origin design frame into that frame.
        body.setAttribute("data-moving-panel", "");
      }}
      onPointerMove={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const offset = Math.max(current.minimum, Math.min(current.maximum, event.clientX - current.start));
        current.panel.style.translate = `${String(offset)}px`;
      }}
      onPointerUp={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const droppedSide = event.clientX < current.midpoint ? "left" : "right";
        const next = Math.abs(event.clientX - current.start) < 4 ? opposite : droppedSide;
        endDrag();
        onMove(next);
      }}
      onLostPointerCapture={(event) => {
        if (drag.current?.pointer === event.pointerId) endDrag();
      }}
    />
  );
}
