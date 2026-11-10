import type {
  AnchorAttachment,
  DesignPlace,
  DesignViewport,
  DiscussionAnchor,
  ShownDesignRequest,
} from "../../generated/bindings";
import type { SpecificationAnchors } from "../discussions/useSpecificationAnchors";
import { areaRegion, elementOffset, maximumPlaces, placePoint, pointAt, regionBox } from "./designSelection";
import type { MarkPosition, PlaceMark } from "./PlaceOverlay";

/** Where a discussion's anchor is in the current saved design, or `null` when it is not attached. */
function attachedAt(anchor: DiscussionAnchor): AnchorAttachment | null {
  const { current } = anchor;
  return "Located" in current && "Attached" in current.Located ? current.Located.Attached : null;
}

/** What the marks of one design are made of. */
export interface PlaceMarkSources {
  specificationId: string;
  path: string;
  /** The saved revision shown; a place of another revision is not drawn. */
  revision: string;
  /** The size the design is shown at; an area is drawn only at the size it was drawn at. */
  viewport: Pick<DesignViewport, "width" | "height">;
  /** Where the element or area the dialog is open on is. */
  selected: MarkPosition | null;
  /** The places of the request kept so far, in all designs. */
  keptCount: number;
  /** The kept places on this design. */
  keptHere: readonly DesignPlace[];
  /** The places of the open discussion when it is a design request. */
  openShown: { id: string; shown: ShownDesignRequest } | null;
  discussionAnchors: SpecificationAnchors;
  openDiscussion: (conversationId: string) => void;
}

/**
 * Where a place with `target` is drawn: an area at its region and a point at its pin when the
 * design is shown at the size they were made at, any other place on the element at `offset`;
 * `null` when it is not drawn.
 */
function positionOf(
  target: Pick<DesignPlace, "target">,
  offset: number | null,
  viewport: Pick<DesignViewport, "width" | "height">,
): MarkPosition | null {
  const region = areaRegion(target);
  if (region !== null) {
    const area = regionBox(region, viewport);
    return area === null ? null : { area };
  }
  const pinned = placePoint(target);
  if (pinned !== null) {
    const point = pointAt(pinned, viewport);
    return point === null ? null : { point };
  }
  return offset === null ? null : { offset };
}

/**
 * The marks the overlay draws on a design (SPEC-024 design §6) and the offsets the frame measures
 * for them (at most {@link maximumPlaces}): the selection, the kept places with their numbers, the
 * open discussion's numbers and a marker for each other unresolved discussion on an element. Areas
 * are drawn at their regions (REQ-236.3) and need no measuring.
 */
export function placeMarks(sources: PlaceMarkSources): { marks: PlaceMark[]; offsets: number[] } {
  const { specificationId, path, revision, viewport, selected, keptCount, keptHere, openShown, discussionAnchors, openDiscussion } =
    sources;
  const listed: PlaceMark[] = [];
  if (selected !== null) {
    listed.push({
      key: "selection",
      at: selected,
      kind: "selection",
      // A pin always shows its number.
      ...(keptCount > 0 || "point" in selected ? { number: keptCount + 1 } : {}),
      label: "area" in selected ? "Selected area" : "point" in selected ? "Selected point" : "Selected element",
    });
  }
  for (const place of keptHere) {
    if (place.not_found || place.source_revision !== revision) continue;
    const at = positionOf(place, elementOffset(place), viewport);
    if (at === null) continue;
    listed.push({
      key: `kept-${String(place.number)}`,
      at,
      kind: "kept",
      number: place.number,
      label: `Place ${String(place.number)}`,
    });
  }
  if (openShown !== null) {
    for (const place of openShown.shown.places) {
      // A posted area records a historical viewport and has no document scroll anchor.
      if (areaRegion(place) !== null) continue;
      const located = attachedAt(place.anchor);
      if (place.specification_id !== specificationId || place.screen_path !== path || located === null) continue;
      if (located.revision !== revision) continue;
      const at = positionOf(place, located.range.start, viewport);
      if (at === null) continue;
      listed.push({
        key: `discussion-${String(place.number)}`,
        at,
        kind: "discussion",
        number: place.number,
        label: `Open discussion, place ${String(place.number)}`,
        onOpen: () => {
          openDiscussion(openShown.id);
        },
      });
    }
  }
  for (const [id, anchor] of discussionAnchors.anchors) {
    const summary = discussionAnchors.summaries.get(id);
    const located = attachedAt(anchor);
    if (
      id === openShown?.id ||
      summary?.resolved === true ||
      anchor.original.relative_path !== path ||
      anchor.original.element?.scope !== "Element" ||
      located === null ||
      located.relative_path !== path ||
      located.revision !== revision
    ) {
      continue;
    }
    listed.push({
      key: `marker-${id}`,
      at: { offset: located.range.start },
      kind: "marker",
      label: `Open discussion ${summary?.title ?? ""}`.trim(),
      onOpen: () => {
        openDiscussion(id);
      },
    });
  }
  const wanted = new Set<number>();
  for (const mark of listed) {
    if ("offset" in mark.at && wanted.size < maximumPlaces) wanted.add(mark.at.offset);
  }
  return { marks: listed, offsets: [...wanted] };
}
