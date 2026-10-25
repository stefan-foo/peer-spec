import type { AnchorAttachment, DesignPlace, DiscussionAnchor, ShownDesignRequest } from "../../generated/bindings";
import type { SpecificationAnchors } from "../discussions/useSpecificationAnchors";
import { elementOffset, maximumPlaces } from "./designSelection";
import type { PlaceMark } from "./PlaceOverlay";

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
  /** The start tag of the element the dialog is open on. */
  selectedOffset: number | null;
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
 * The marks the overlay draws on a design (SPEC-024 design §6) and the offsets the frame measures
 * for them (at most {@link maximumPlaces}): the selection, the kept places with their numbers, the
 * open discussion's numbers and a marker for each other unresolved discussion on an element.
 */
export function placeMarks(sources: PlaceMarkSources): { marks: PlaceMark[]; offsets: number[] } {
  const { specificationId, path, revision, selectedOffset, keptCount, keptHere, openShown, discussionAnchors, openDiscussion } =
    sources;
  const listed: PlaceMark[] = [];
  if (selectedOffset !== null) {
    listed.push({
      key: "selection",
      offset: selectedOffset,
      kind: "selection",
      ...(keptCount > 0 ? { number: keptCount + 1 } : {}),
      label: "Selected element",
    });
  }
  for (const place of keptHere) {
    const offset = elementOffset(place);
    if (offset === null || place.not_found || place.source_revision !== revision) continue;
    listed.push({
      key: `kept-${String(place.number)}`,
      offset,
      kind: "kept",
      number: place.number,
      label: `Place ${String(place.number)}`,
    });
  }
  if (openShown !== null) {
    for (const place of openShown.shown.places) {
      const located = attachedAt(place.anchor);
      if (place.specification_id !== specificationId || place.screen_path !== path || located === null) continue;
      if (located.revision !== revision) continue;
      listed.push({
        key: `discussion-${String(place.number)}`,
        offset: located.range.start,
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
      offset: located.range.start,
      kind: "marker",
      label: `Open discussion ${summary?.title ?? ""}`.trim(),
      onOpen: () => {
        openDiscussion(id);
      },
    });
  }
  const wanted = new Set<number>();
  for (const mark of listed) {
    if (wanted.size < maximumPlaces) wanted.add(mark.offset);
  }
  return { marks: listed, offsets: [...wanted] };
}
