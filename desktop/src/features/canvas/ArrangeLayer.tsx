import type { Box, Point, Room, StageTransform } from "./canvasGeometry";
import { onScreen, startElementBox } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";
import type { CanvasArrange } from "./useCanvasArrange";

/** How far right of its screen or element the round step handle sits, in CSS pixels. */
const handleGap = 12;

function outline(box: Box) {
  return { left: box.x, top: box.y, width: box.width, height: box.height };
}

/**
 * What arranging draws over the canvas at constant size (SPEC-024 REQ-234.1): the outlines of the
 * selected nodes, the corner handle that resizes a single selected node, and on a selected screen
 * the element under the pointer, the picked start element and the round handle at its right (or at
 * the screen's right) that drags a new step, with the step being dragged and the screen it would
 * end at. Only the handles take the pointer.
 */
export function ArrangeLayer({
  model,
  transform,
  room,
  arrange,
}: {
  model: CanvasModel;
  transform: StageTransform;
  room: Room;
  arrange: CanvasArrange;
}) {
  const { selectedNodes, selectedScreen, pick, hover, stepDrag } = arrange;
  const only = selectedNodes.size === 1 ? ([...selectedNodes][0] ?? null) : null;
  const onlyBox = only === null ? undefined : model.boxes.get(only);
  const screenBox = selectedScreen === null ? undefined : model.boxes.get(selectedScreen);
  const shownBox = (box: Box | null | undefined) =>
    box === null || box === undefined ? null : onScreen(box, transform);
  const hoverBox = shownBox(
    screenBox === undefined || hover === null ? null : startElementBox(screenBox, hover.bounds),
  );
  const pickBox = shownBox(
    screenBox === undefined || pick === null ? null : startElementBox(screenBox, pick.bounds),
  );
  const screenShown = shownBox(screenBox);
  const handleFrom = pickBox ?? screenShown;
  const handle: Point | null =
    handleFrom === null || selectedScreen === null
      ? null
      : { x: handleFrom.x + handleFrom.width + handleGap, y: handleFrom.y + handleFrom.height / 2 };
  const corner = shownBox(onlyBox);
  const targetBox = shownBox(stepDrag?.target == null ? null : model.boxes.get(stepDrag.target));

  return (
    <div className="canvas-arrange" data-busy={arrange.busy || undefined}>
      {[...selectedNodes].map((id) => {
        const box = shownBox(model.boxes.get(id));
        return box === null ? null : (
          <span key={id} className="canvas-arrange-selected" data-node-id={id} style={outline(box)} />
        );
      })}
      {hoverBox !== null && <span className="canvas-arrange-hover" style={outline(hoverBox)} />}
      {pickBox !== null && <span className="canvas-arrange-pick" style={outline(pickBox)} />}
      {targetBox !== null && <span className="canvas-arrange-target" style={outline(targetBox)} />}
      {stepDrag !== null && (
        <svg className="canvas-arrange-drag" width={room.width} height={room.height}>
          <line
            x1={stepDrag.origin.x}
            y1={stepDrag.origin.y}
            x2={stepDrag.pointer.x}
            y2={stepDrag.pointer.y}
          />
        </svg>
      )}
      {corner !== null && only !== null && (
        <span
          className="canvas-resize-handle"
          role="presentation"
          title="Drag to resize"
          data-node-id={only}
          style={{ left: corner.x + corner.width, top: corner.y + corner.height }}
          onPointerDown={(event) => {
            arrange.onResizePointerDown(event, only);
          }}
        />
      )}
      {handle !== null && selectedScreen !== null && (
        <span
          className="canvas-step-handle"
          role="presentation"
          title={
            pick === null
              ? "Drag to a screen to add a step"
              : "Drag to a screen to add a step from this element"
          }
          data-node-id={selectedScreen}
          data-from-element={pick === null ? undefined : true}
          style={{ left: handle.x, top: handle.y }}
          onPointerDown={(event) => {
            arrange.onStepHandlePointerDown(event, selectedScreen, handle);
          }}
        />
      )}
    </div>
  );
}
