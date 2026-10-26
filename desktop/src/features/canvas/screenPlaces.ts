import type { DesignPlaceInput } from "../../generated/bindings";
import type { DrawnBox, PlaceScreen } from "../design/designSelection";
import type { AreaPart } from "../design/useDesignSelection";
import type { Box } from "./canvasGeometry";
import type { DesignScreen } from "./canvasModel";

/**
 * Places on the screens of a canvas (SPEC-024 REQ-232.5, REQ-236.1): which screen a place is on,
 * an area drawn across screens cut into one region per screen, and the quote line of a request
 * whose places are on several screens. Pure.
 */

/** A drag smaller than this on one screen, in its CSS pixels, leaves that screen out of an area. */
const minimumPart = 4;

/** `screen` as the screen of a place: its design at its saved revision, at the node's size. */
export function placeScreenOf(screen: DesignScreen): PlaceScreen {
  return {
    path: screen.file,
    revision: screen.revision,
    viewport: {
      width: Math.max(1, Math.round(screen.box.width)),
      height: Math.max(1, Math.round(screen.box.height)),
      name: null,
    },
    node: screen.id,
  };
}

/**
 * The parts of the area `drawn` (canvas coordinates) on each of `screens` it covers, in the
 * screen's CSS pixels, in reading order (top to bottom, then left to right). A screen the area
 * barely touches is left out.
 */
export function areaParts(drawn: Box, screens: readonly DesignScreen[]): AreaPart[] {
  return screens
    .flatMap((screen) => {
      const { box } = screen;
      const left = Math.max(drawn.x, box.x);
      const top = Math.max(drawn.y, box.y);
      const right = Math.min(drawn.x + drawn.width, box.x + box.width);
      const bottom = Math.min(drawn.y + drawn.height, box.y + box.height);
      if (right - left < minimumPart || bottom - top < minimumPart) return [];
      const part: DrawnBox = {
        x: Math.round(left - box.x),
        y: Math.round(top - box.y),
        width: Math.round(right - left),
        height: Math.round(bottom - top),
      };
      return [{ screen: placeScreenOf(screen), box: part, order: [box.y, box.x] as const }];
    })
    .sort((a, b) => a.order[0] - b.order[0] || a.order[1] - b.order[1])
    .map(({ screen, box }) => ({ screen, box }));
}

/** One string per screen of a canvas: its design and node. */
export function screenKey(place: Pick<DesignPlaceInput, "screen_path" | "screen_node">): string {
  return `${place.screen_path}\u0000${place.screen_node ?? ""}`;
}

/**
 * The quote line of a request whose places (kept, the open selection and an area's other parts)
 * are on several screens (REQ-179.6): "Area · ‹screen›, ‹screen›" for one area across screens,
 * "‹n› elements on ‹m› screens" when they are all elements, else "‹n› places on ‹m› screens";
 * `null` while they are all on one screen, whose name the quote line shows after the selection.
 */
export function canvasQuote(
  places: readonly Pick<DesignPlaceInput, "screen_path" | "screen_node" | "target">[],
  nameOf: (node: string | null) => string,
): string | null {
  const screens = [...new Map(places.map((place) => [screenKey(place), place.screen_node])).values()];
  if (screens.length < 2) return null;
  const areas = places.every((place) => typeof place.target === "object" && "Area" in place.target);
  if (areas && places.length === screens.length) return `Area · ${screens.map(nameOf).join(", ")}`;
  const elements = places.every((place) => typeof place.target === "object" && "Element" in place.target);
  return `${String(places.length)} ${elements ? "elements" : "places"} on ${String(screens.length)} screens`;
}
