import { type CSSProperties, type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Icon, IconButton } from "../components";
import { type DockEdge, type DockRegion, type RegionPlacement, oppositeSide } from "./windowLayout";

const names: Record<DockRegion, string> = { navigator: "Projects", panel: "Discussions", git: "Git" };
const edges: readonly DockEdge[] = ["left", "right", "bottom"];
const targetFraction = 0.25;
const dragThreshold = 6;

interface DockDrag {
  pointer: number;
  button: HTMLButtonElement;
  container: HTMLElement;
  startX: number;
  startY: number;
}

interface DockPreview {
  container: HTMLElement;
  position: { x: number; y: number } | null;
  target: DockEdge | null;
}

function previewAt(drag: DockDrag, x: number, y: number, side: DockEdge, allowsBottom: boolean): DockPreview {
  if (Math.hypot(x - drag.startX, y - drag.startY) < dragThreshold) {
    return { container: drag.container, position: null, target: null };
  }
  const { left, top, width, height } = drag.container.getBoundingClientRect();
  const position = { x: x - left, y: y - top };
  const across = position.x / width;
  const down = position.y / height;
  let edge: DockEdge | null = null;
  if (across >= 0 && across <= 1 && down >= 0 && down <= 1) {
    if (allowsBottom && down >= 1 - targetFraction) edge = "bottom";
    else if (across <= targetFraction) edge = "left";
    else if (across >= 1 - targetFraction) edge = "right";
  }
  return { container: drag.container, position, target: edge === side ? null : edge };
}

/** Keeps the tool in place while showing the available destinations under the pointer. */
export function RegionMoveButton({
  region,
  side,
  onMove,
}: RegionPlacement<DockEdge> & { region: DockRegion }) {
  const drag = useRef<DockDrag | null>(null);
  const [preview, setPreview] = useState<DockPreview | null>(null);
  const moving = preview !== null;
  const allowsBottom = region === "git";
  const name = names[region];

  const endDrag = useCallback(() => {
    const current = drag.current;
    if (current === null) return;
    drag.current = null;
    setPreview(null);
    if (current.button.hasPointerCapture(current.pointer)) {
      current.button.releasePointerCapture(current.pointer);
    }
  }, []);
  useEffect(() => {
    if (!moving) return;
    // Tooltips can consume Escape in capture before it reaches the focused grip.
    const cancelOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      endDrag();
    };
    window.addEventListener("keydown", cancelOnEscape, true);
    return () => {
      window.removeEventListener("keydown", cancelOnEscape, true);
    };
  }, [endDrag, moving]);
  const movePointer = (event: PointerEvent<HTMLButtonElement>) => {
    const current = drag.current;
    if (current?.pointer === event.pointerId) {
      setPreview(previewAt(current, event.clientX, event.clientY, side, allowsBottom));
    }
  };
  const cancelPointer = (event: PointerEvent<HTMLButtonElement>) => {
    if (drag.current?.pointer === event.pointerId) endDrag();
  };

  return (
    <>
      <IconButton
        size="small"
        label={`Move ${name}`}
        title={
          allowsBottom
            ? "Drag Git to an edge or use the Left, Right and Down arrow keys"
            : `Drag ${name} to an edge or use the Left and Right arrow keys`
        }
        aria-keyshortcuts={allowsBottom ? "ArrowLeft ArrowRight ArrowDown" : "ArrowLeft ArrowRight"}
        icon={<Icon name="dockGrip" />}
        data-region-move={region}
        onClick={(event) => {
          // Keyboard and assistive technology can activate the handle without dragging.
          if (event.detail === 0 && drag.current === null) {
            onMove(side === "bottom" ? "right" : oppositeSide(side));
          }
        }}
        onKeyDown={(event) => {
          if (drag.current !== null) return;
          let edge: DockEdge;
          if (event.key === "ArrowLeft") edge = "left";
          else if (event.key === "ArrowRight") edge = "right";
          else if (allowsBottom && event.key === "ArrowDown") edge = "bottom";
          else return;
          event.preventDefault();
          onMove(edge);
        }}
        onPointerDown={(event) => {
          if (event.button !== 0 || drag.current !== null) return;
          const button = event.currentTarget;
          const container = button.closest<HTMLElement>(".shell");
          if (container === null) return;
          // WebKit can leave focus elsewhere on a mouse press. Escape belongs to the active grip.
          button.focus({ preventScroll: true });
          button.setPointerCapture(event.pointerId);
          drag.current = {
            pointer: event.pointerId,
            button,
            container,
            startX: event.clientX,
            startY: event.clientY,
          };
          // The overlay shields embedded frames from the captured pointer's release in CEF.
          setPreview({ container, position: null, target: null });
        }}
        onPointerMove={movePointer}
        onPointerUp={(event) => {
          const current = drag.current;
          if (current?.pointer !== event.pointerId) return;
          const { target } = previewAt(current, event.clientX, event.clientY, side, allowsBottom);
          endDrag();
          if (target !== null) onMove(target);
        }}
        onPointerCancel={cancelPointer}
        onLostPointerCapture={cancelPointer}
      />
      {preview !== null &&
        createPortal(
          <div
            className="dock-preview"
            aria-hidden="true"
            data-bottom={allowsBottom || undefined}
            data-dock-target={preview.target ?? undefined}
            style={{ "--dock-target-size": `${String(targetFraction * 100)}%` } as CSSProperties}
          >
            {preview.position !== null && (
              <>
                {edges
                  .filter((edge) => edge !== side && (edge !== "bottom" || allowsBottom))
                  .map((edge) => (
                    <div key={edge} className="dock-target" data-edge={edge}>
                      <span>Dock {edge}</span>
                    </div>
                  ))}
                <div
                  className="dock-preview-label"
                  style={
                    {
                      "--dock-pointer-x": `${String(preview.position.x)}px`,
                      "--dock-pointer-y": `${String(preview.position.y)}px`,
                    } as CSSProperties
                  }
                >
                  {name}
                </div>
              </>
            )}
          </div>,
          preview.container,
        )}
    </>
  );
}
