import { useCallback, useEffect, useRef } from "react";

import { Icon, IconButton } from "../components";
import { type DockRegion, type RegionPlacement, type RegionSide, oppositeSide } from "./windowLayout";

const names: Record<DockRegion, string> = { navigator: "Projects", panel: "Discussions", git: "Git" };

/** The tool follows a drag across the workspace and docks only when dropped at the opposite edge. */
export function RegionMoveButton({
  region,
  side,
  onMove,
}: RegionPlacement & { region: DockRegion }) {
  const drag = useRef<{
    pointer: number;
    element: HTMLElement;
    container: HTMLElement;
    start: number;
    minimum: number;
    maximum: number;
    bounds: DOMRect;
  } | null>(null);
  const opposite = oppositeSide(side);
  const name = names[region];
  const endDrag = useCallback(() => {
    const current = drag.current;
    if (current === null) return;
    current.element.style.removeProperty("translate");
    current.element.removeAttribute("data-dragging-region");
    current.container.removeAttribute("data-moving-region");
    current.container.removeAttribute("data-dock-target");
    drag.current = null;
  }, []);
  useEffect(() => endDrag, [endDrag]);

  const dropSide = (bounds: DOMRect, x: number, y: number): RegionSide | null => {
    if (x < bounds.left || x > bounds.right || y < bounds.top || y > bounds.bottom) return null;
    const distance = bounds.width / 4;
    if (side === "right" && x <= bounds.left + distance) return "left";
    if (side === "left" && x >= bounds.right - distance) return "right";
    return null;
  };

  return (
    <IconButton
      size="small"
      label={`Move ${name}`}
      title={`Drag ${name} to an edge or use the Left and Right arrow keys`}
      aria-keyshortcuts="ArrowLeft ArrowRight"
      icon={<Icon name="dockGrip" />}
      data-region-move={region}
      onClick={(event) => {
        // Keyboard and assistive technology can activate the handle without dragging.
        if (event.detail === 0) onMove(opposite);
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && drag.current !== null) {
          event.preventDefault();
          event.stopPropagation();
          endDrag();
        }
        if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
        event.preventDefault();
        onMove(event.key === "ArrowLeft" ? "left" : "right");
      }}
      onPointerDown={(event) => {
        if (event.button !== 0 || drag.current !== null) return;
        const element = event.currentTarget.closest<HTMLElement>(`#shell-${region}`);
        const container = element?.closest<HTMLElement>(".shell");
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
          bounds,
        };
        // Keep CEF from routing a release over an embedded frame into that frame.
        container.setAttribute("data-moving-region", "");
        element.setAttribute("data-dragging-region", "");
      }}
      onPointerMove={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const delta = event.clientX - current.start;
        const offset = Math.abs(delta) < 6 ? 0 : Math.max(current.minimum, Math.min(current.maximum, delta));
        current.element.style.translate = `${String(offset)}px`;
        const target = Math.abs(delta) < 6 ? null : dropSide(current.bounds, event.clientX, event.clientY);
        if (target === null) current.container.removeAttribute("data-dock-target");
        else current.container.setAttribute("data-dock-target", target);
      }}
      onPointerUp={(event) => {
        const current = drag.current;
        if (current?.pointer !== event.pointerId) return;
        const next = Math.abs(event.clientX - current.start) < 6 ? null : dropSide(current.bounds, event.clientX, event.clientY);
        // The layout measures the dragged region here to start its animation at the drop.
        if (next !== null) onMove(next);
        endDrag();
      }}
      onPointerCancel={(event) => {
        if (drag.current?.pointer === event.pointerId) endDrag();
      }}
      onLostPointerCapture={(event) => {
        if (drag.current?.pointer === event.pointerId) endDrag();
      }}
    />
  );
}
