import type { PlaceBounds } from "../../generated/bindings";
import { type DrawnBox, drawnBox } from "./designSelection";

/** What the overlay draws for one element of the design. */
export interface PlaceMark {
  /** Names the mark between renders. */
  key: string;
  /** The start tag of the element in the revision shown; its box is the frame's report for it. */
  offset: number;
  /**
   * `selection` is the open dialog's element, `kept` a place waiting in the tray, `discussion` a
   * place of the open discussion, and `marker` where another discussion of the design begins.
   */
  kind: "selection" | "kept" | "discussion" | "marker";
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

function placed(box: DrawnBox, scale: number): { left: number; top: number; width: number; height: number } {
  return { left: box.x * scale, top: box.y * scale, width: box.width * scale, height: box.height * scale };
}

/**
 * The places of a design, drawn by the application above its frame (SPEC-024 design §6): the
 * element under the pointer, the selection, the kept places with their numbers, the open
 * discussion's numbers and a marker for each other discussion. They are drawn here, from the
 * boxes the frame measured and the frame's scale, so the design cannot draw a number of its own
 * into the application. A place the design does not draw at this size has no mark (REQ-179.3).
 * The overlay takes no pointer, except on a badge, which opens its discussion.
 */
export function PlaceOverlay({
  marks,
  reports,
  hover,
  scale,
}: {
  marks: readonly PlaceMark[];
  reports: PlaceReports;
  /** The element under the pointer, in the frame's CSS pixels. */
  hover: DrawnBox | null;
  /** The frame's scale: the boxes are in the frame's CSS pixels. */
  scale: number;
}) {
  return (
    <div className="design-overlay">
      {hover !== null && <div className="design-mark" data-kind="hover" style={placed(hover, scale)} />}
      {marks.map((mark) => {
        const report = reports.get(mark.offset);
        const box = report === undefined || !report.visible ? null : drawnBox(report.bounds);
        if (box === null) return null;
        const at = placed(box, scale);
        return (
          <div key={mark.key} className="design-mark" data-kind={mark.kind} style={at}>
            <Badge mark={mark} />
          </div>
        );
      })}
    </div>
  );
}

function Badge({ mark }: { mark: PlaceMark }) {
  if (mark.kind === "selection" && mark.number === undefined) return null;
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
