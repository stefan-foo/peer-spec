import type { DesignPlaceComponent, PlaceBounds } from "../../generated/bindings";
import { type DrawnBox, type FramePoint, componentLabel, drawnBox } from "./designSelection";

/** The label of a component's outline sits inside its box when there is no room above it. */
const componentLabelHeight = 18;

/** A pointed element's nearest component (design §6), dashed with a label ("table · Plans", "ul · 5 items"). */
export interface ComponentMark {
  box: DrawnBox;
  label: string;
}

/** What the pointer is over: the element, outlined, and its nearest component, in the frame's CSS pixels. */
export interface HoverMark {
  element: DrawnBox;
  component: ComponentMark | null;
}

/** The hover of an element's box and its component, or `null` without a box. */
export function hoverMarkOf(element: DrawnBox | null, component: DesignPlaceComponent | null): HoverMark | null {
  if (element === null) return null;
  const box = component === null ? null : drawnBox(component.bounds);
  return { element, component: component === null || box === null ? null : { box, label: componentLabel(component) } };
}

/**
 * Where a mark is: on an element, by the start tag of the element in the revision shown (its box is
 * the frame's report for it), on an area, by its region in the frame's CSS pixels (REQ-236.3), or
 * at a point, where its pin is drawn (SPEC-034 D8).
 */
export type MarkPosition = { offset: number } | { area: DrawnBox } | { point: FramePoint };

/** What the overlay draws for one element or area of the design. */
export interface PlaceMark {
  /** Names the mark between renders. */
  key: string;
  at: MarkPosition;
  /**
   * `selection` is the open dialog's element or area, `kept` a place waiting in the tray, `discussion` a
   * place of the open discussion, and `marker` where another discussion of the design begins. In a
   * rendered review (REQ-186.2), `added` outlines a changed or added element after the change and
   * `removed` a changed or removed one before it; neither has a badge.
   */
  kind: "selection" | "kept" | "discussion" | "marker" | "added" | "removed";
  /** The number the badge shows; a marker has none. */
  number?: number;
  /** Names the badge for assistive technology. */
  label: string;
  /** Opens the discussion the badge belongs to (REQ-181.6). */
  onOpen?: () => void;
}

/**
 * What the frame last reported about a place: where it is, whether it is drawn at this size and its
 * computed styles (which the properties panel shows).
 */
export type PlaceReports = ReadonlyMap<number, Pick<PlaceBounds, "bounds" | "visible" | "styles">>;

/** What a frame's `Boxes` reported about its places, by the offset of each. */
export function reportsOf(places: readonly PlaceBounds[]): PlaceReports {
  return new Map(
    places.map((place) => [place.offset, { bounds: place.bounds, visible: place.visible, styles: place.styles }]),
  );
}

export function placed(box: DrawnBox, scale: number): { left: number; top: number; width: number; height: number } {
  return { left: box.x * scale, top: box.y * scale, width: box.width * scale, height: box.height * scale };
}

/** The box `mark` is drawn at, or `null` when its element is not measured or not drawn at this size. */
function boxOf(mark: PlaceMark, reports: PlaceReports): DrawnBox | null {
  if ("area" in mark.at) return mark.at.area;
  // A pin has no size: its badge is centred on the point.
  if ("point" in mark.at) return { ...mark.at.point, width: 0, height: 0 };
  const report = reports.get(mark.at.offset);
  return report === undefined || !report.visible ? null : drawnBox(report.bounds);
}

/**
 * The places of a design, drawn by the application above its frame (SPEC-024 design §6): the
 * element under the pointer, the selection (an element or an area), the kept places with their numbers, the open
 * discussion's numbers and a marker for each other discussion. They are drawn here, from the
 * boxes the frame measured and the frame's scale, so the design cannot draw a number of its own
 * into the application. A place the design does not draw at this size has no mark (REQ-179.3).
 * The overlay takes no pointer, except on a badge, which opens its discussion.
 */
export function PlaceOverlay({
  marks,
  reports,
  hover,
  component = null,
  drawing = null,
  scale,
}: {
  marks: readonly PlaceMark[];
  reports: PlaceReports;
  /** The element under the pointer, in the frame's CSS pixels. */
  hover: DrawnBox | null;
  /** The nearest component of the element under the pointer, in the frame's CSS pixels. */
  component?: ComponentMark | null;
  /** The area being dragged with Point, in the frame's CSS pixels. */
  drawing?: DrawnBox | null;
  /** The frame's scale: the boxes are in the frame's CSS pixels. */
  scale: number;
}) {
  return (
    <div className="design-overlay">
      {component !== null && (
        <div className="design-mark" data-kind="component" style={placed(component.box, scale)}>
          <span className="design-component-label" data-inside={component.box.y * scale < componentLabelHeight || undefined}>
            {component.label}
          </span>
        </div>
      )}
      {hover !== null && <div className="design-mark" data-kind="hover" style={placed(hover, scale)} />}
      {drawing !== null && <div className="design-mark" data-kind="drawing" data-area style={placed(drawing, scale)} />}
      {marks.map((mark) => {
        const box = boxOf(mark, reports);
        if (box === null) return null;
        return (
          <div
            key={mark.key}
            className="design-mark"
            data-kind={mark.kind}
            data-area={"area" in mark.at || undefined}
            data-point={"point" in mark.at || undefined}
            style={placed(box, scale)}
          >
            <Badge mark={mark} />
          </div>
        );
      })}
    </div>
  );
}

function Badge({ mark }: { mark: PlaceMark }) {
  if (
    (mark.kind === "selection" || mark.kind === "added" || mark.kind === "removed") &&
    mark.number === undefined &&
    !("point" in mark.at)
  ) {
    return null;
  }
  const content = mark.number === undefined ? null : String(mark.number);
  if (mark.onOpen === undefined) {
    return (
      <span className="design-badge" data-kind={mark.kind} role="img" aria-label={mark.label}>
        {content}
      </span>
    );
  }
  return (
    <button
      type="button"
      className="design-badge"
      data-kind={mark.kind}
      aria-label={mark.label}
      onClick={mark.onOpen}
      onPointerDown={(event) => {
        // Opening a discussion keeps the focus where it is.
        event.preventDefault();
      }}
    >
      {content}
    </button>
  );
}
