import type { CanvasModel } from "./canvasModel";

/**
 * The boxes of a canvas that run nothing, in canvas coordinates inside the moved and scaled world:
 * its sections (behind everything, in their colour) and the stand-ins of screens that cannot be
 * shown and of nodes the canvas view does not draw. Their labels are drawn by `CanvasOverlay`.
 */
export function CanvasBoxes({ model }: { model: CanvasModel }) {
  return (
    <>
      {model.sections.map((section) => (
        <div
          key={section.id}
          className="canvas-section"
          data-color={section.color ?? undefined}
          style={{
            left: section.box.x,
            top: section.box.y,
            width: section.box.width,
            height: section.box.height,
            ...(section.color?.startsWith("#") === true ? { "--canvas-section-color": section.color } : {}),
          }}
        />
      ))}
      {model.standIns.map((standIn) => (
        <div
          key={standIn.id}
          className="canvas-stand-in"
          data-node-id={standIn.id}
          data-placeholder={standIn.file === null || undefined}
          style={{
            left: standIn.box.x,
            top: standIn.box.y,
            width: standIn.box.width,
            height: standIn.box.height,
          }}
        />
      ))}
    </>
  );
}
