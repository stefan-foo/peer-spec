import { Icon, IconButton } from "../../components";

/** Where a rendered diagram is, in the frame's CSS pixels, as the renderer reports it. */
export interface DiagramViewport {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The renderer's `diagramViewports` report: the frame's viewport and the diagrams in it. */
export interface DiagramReport {
  viewportWidth: number;
  viewportHeight: number;
  diagrams: DiagramViewport[];
}

/** A diagram smaller than this gets no controls (`reader.md` section 3). */
const minimumWidth = 78;
const minimumHeight = 30;

function numberField(value: unknown, name: string): number | null {
  const field = typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : null;
  return typeof field === "number" && Number.isFinite(field) ? field : null;
}

/** Reads a `diagramViewports` payload the core has validated; `null` when it is not one. */
export function parseDiagramReport(payload: unknown): DiagramReport | null {
  const viewportWidth = numberField(payload, "viewportWidth");
  const viewportHeight = numberField(payload, "viewportHeight");
  const list =
    typeof payload === "object" && payload !== null ? (payload as Record<string, unknown>)["diagrams"] : null;
  if (
    viewportWidth === null ||
    viewportHeight === null ||
    viewportWidth <= 0 ||
    viewportHeight <= 0 ||
    !Array.isArray(list)
  ) {
    return null;
  }
  const diagrams: DiagramViewport[] = [];
  for (const entry of list as unknown[]) {
    const id = typeof entry === "object" && entry !== null ? (entry as Record<string, unknown>)["id"] : null;
    const x = numberField(entry, "x");
    const y = numberField(entry, "y");
    const width = numberField(entry, "width");
    const height = numberField(entry, "height");
    if (typeof id === "string" && x !== null && y !== null && width !== null && height !== null) {
      diagrams.push({ id, x, y, width, height });
    }
  }
  return { viewportWidth, viewportHeight, diagrams };
}

/**
 * The zoom controls over each diagram (`reader.md` section 3): zoom out, fit and zoom in, at the
 * top-right of the diagram's visible part. They lie in the content surface's scroll container over
 * the frame, which is sized to its document, so a diagram's document rectangle is where its
 * controls go and they scroll with it; within that rectangle they stick to the top of the view
 * (`position: sticky`), so they stay reachable while a tall diagram scrolls. They do not scale with
 * the document's magnification.
 */
export function DiagramControls({
  report,
  onZoom,
  onReset,
}: {
  report: DiagramReport;
  onZoom: (diagramId: string, factor: number) => void;
  onReset: (diagramId: string) => void;
}) {
  return (
    <div className="diagram-controls" role="group" aria-label="Diagram zoom controls">
      {report.diagrams.map((diagram) => {
        if (diagram.width < minimumWidth || diagram.height < minimumHeight) return null;
        return (
          <div
            key={diagram.id}
            className="diagram-controls-anchor"
            style={{
              left: `${String(diagram.x)}px`,
              top: `${String(diagram.y)}px`,
              width: `${String(diagram.width)}px`,
              height: `${String(diagram.height)}px`,
            }}
          >
            <div className="diagram-controls-hud">
              <IconButton
                variant="borderless"
                size="mini"
                label="Zoom out diagram"
                icon={<Icon name="remove" size={12} />}
                onClick={() => {
                  onZoom(diagram.id, 1 / 1.2);
                }}
              />
              <IconButton
                variant="borderless"
                size="mini"
                label="Fit diagram"
                icon={
                  <span className="diagram-controls-fit">
                    <Icon name="refresh" size={12} />
                  </span>
                }
                onClick={() => {
                  onReset(diagram.id);
                }}
              />
              <IconButton
                variant="borderless"
                size="mini"
                label="Zoom in diagram"
                icon={<Icon name="add" size={12} />}
                onClick={() => {
                  onZoom(diagram.id, 1.2);
                }}
              />
            </div>
          </div>
        );
      })}
    </div>
  );
}
