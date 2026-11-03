import type { DrawnBox } from "../design/designSelection";
import { type PlaceMark, PlaceOverlay, type PlaceReports, hoverMarkOf } from "../design/PlaceOverlay";
import { type Room, type StageTransform, onScreen } from "./canvasGeometry";
import type { DesignScreen } from "./canvasModel";

const noReports: PlaceReports = new Map();

/**
 * The places of a request on the canvas's screens (SPEC-024 REQ-232.5, design §6): for each screen
 * with marks, the design's place overlay laid over the screen where it is drawn, outside the
 * scaled stage, so outlines and numbers keep their size at every zoom (REQ-232.2). Marks are
 * drawn from the boxes each live screen's frame measured; an area needs none. Pictures of the
 * request show them (REQ-183.1).
 */
export function CanvasPlaces({
  screens,
  marks,
  reports,
  hover,
  transform,
  room,
}: {
  screens: readonly DesignScreen[];
  marks: ReadonlyMap<string, PlaceMark[]>;
  reports: ReadonlyMap<string, PlaceReports>;
  /** The element under the pointer, on the screen holding Select. */
  hover: { screen: string; box: DrawnBox } | null;
  transform: StageTransform;
  room: Room;
}) {
  return (
    <div className="canvas-places">
      {screens.map((screen) => {
        const screenMarks = marks.get(screen.id) ?? [];
        const screenHover = hover?.screen === screen.id ? hover.box : null;
        if (screenMarks.length === 0 && screenHover === null) return null;
        const shown = onScreen(screen.box, transform);
        if (
          shown.x > room.width ||
          shown.y > room.height ||
          shown.x + shown.width < 0 ||
          shown.y + shown.height < 0
        )
          return null;
        return (
          <div
            key={screen.id}
            className="canvas-places-screen"
            data-node-id={screen.id}
            style={{ left: shown.x, top: shown.y, width: shown.width, height: shown.height }}
          >
            <PlaceOverlay
              marks={screenMarks}
              reports={reports.get(screen.id) ?? noReports}
              hover={hoverMarkOf(screenHover, null)}
              scale={transform.scale}
            />
          </div>
        );
      })}
    </div>
  );
}
