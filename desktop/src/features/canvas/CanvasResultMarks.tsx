import { type StageTransform, onScreen } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";
import type { ResultMark } from "./useCanvasResult";

/** What each mark's badge reads. */
const badges: Readonly<Record<ResultMark, string>> = { changed: "Changed", new: "New" };

/**
 * The outlines of a canvas result (SPEC-024 REQ-238.1) at constant size over the stage: a screen
 * the result changes is outlined with "Changed", one it adds is outlined dashed with "New". They
 * take no pointer input and are hidden from pictures.
 */
export function CanvasResultMarks({
  model,
  marks,
  transform,
}: {
  model: CanvasModel;
  marks: ReadonlyMap<string, ResultMark>;
  transform: StageTransform;
}) {
  return (
    <div className="canvas-result-marks" aria-hidden="true">
      {[...marks].map(([id, mark]) => {
        const box = model.boxes.get(id);
        if (box === undefined) return null;
        const shown = onScreen(box, transform);
        return (
          <span
            key={id}
            className="canvas-result-mark"
            data-kind={mark}
            data-node-id={id}
            style={{ left: shown.x, top: shown.y, width: shown.width, height: shown.height }}
          >
            <span className="canvas-result-badge">{badges[mark]}</span>
          </span>
        );
      })}
    </div>
  );
}
