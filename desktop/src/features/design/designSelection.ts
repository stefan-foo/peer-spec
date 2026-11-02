/**
 * What the interface makes of an element the person picked, or an area the person drew, in a design
 * (SPEC-024 REQ-179, REQ-236, design §6, §24): the place it sends, the label and starters the
 * selection dialog shows, and where the overlay draws it. Pure; the core checks the pick and owns
 * the anchor.
 */
import type {
  ComputedStyles,
  DesignBounds,
  DesignPick,
  DesignPoint,
  DesignPlaceDetails,
  DesignPlaceInput,
  DesignViewport,
  PathStep,
  PlaceReason,
  Region,
  StandIn,
} from "../../generated/bindings";
import designProtocol from "../../../../renderer/design/protocol.json";

/** The most places one request carries (REQ-179.1); the core's limit, read from the design protocol. */
export const maximumPlaces: number = designProtocol.limits.maximumPlaces;

/** What kind of element a selected element is. */
export type ElementKind = "button" | "text" | "container";

/** What the selection dialog is open on, which chooses its starters: an element's kind, a point, an area or a whole screen. */
export type SelectionKind = ElementKind | "point" | "area" | "screen";

/**
 * The screen a place is made on: the design `path` at the saved `revision`, shown at `viewport`,
 * and on a canvas the screen's `node` (REQ-179.5).
 */
export interface PlaceScreen {
  path: string;
  revision: string;
  viewport: DesignViewport;
  node: string | null;
}

/** An element picked in the shown design. */
export interface PickedPlace {
  /** The start tag of the place in the revision on screen. */
  offset: number;
  /** The place's tag name in the source (lowercase): a custom element names a component (REQ-235.3). */
  tag: string;
  /** The place as the request sends it; its words are the dialog's field. */
  input: DesignPlaceInput;
  kind: ElementKind;
  /** What the quote line calls the element: its accessible name, its text or its tag. */
  label: string;
  /** Why the place is where it is; a stand-in is explained in the quote line. */
  reason: PlaceReason;
  /** The element's text when it holds only text in the file and the frame (Text edits it), else `null`. */
  text: string | null;
  /** The computed styles the frame reported with the pick. */
  styles: ComputedStyles;
}

const buttonTags: ReadonlySet<string> = new Set(["button", "summary"]);

/** The kind of element `pick` is: a button, an element that holds only text, or a container. */
export function selectionKindOf(pick: DesignPick): ElementKind {
  if (buttonTags.has(pick.tag) || pick.role === "button") return "button";
  return pick.text_only ? "text" : "container";
}

/** The three starters of each kind of selection (REQ-179.7); presentation text only. */
export const starters: Readonly<Record<SelectionKind, readonly [string, string, string]>> = {
  button: ["Make it the main action", "Make it less prominent", "Clearer label"],
  text: ["Shorter, clearer wording", "Make it stand out more", "Make it quieter"],
  container: ["Tighter spacing", "Clearer hierarchy", "Use the design’s own tokens"],
  point: ["Change this", "Make it stand out more", "Match the rest of the design"],
  area: ["Simplify this part", "Make it easier to scan", "Match the rest of the design"],
  screen: ["Clearer hierarchy", "Make it easier to scan", "Use the design’s own tokens"],
};

function stepName(step: PathStep): string {
  return `${step.tag}${step.id === null || step.id === "" ? "" : `#${step.id}`}${step.classes.map((name) => `.${name}`).join("")}`;
}

/** The `tag#id.class` steps of the clicked element's own path, as a stand-in records them. */
function standInOf(pick: DesignPick): StandIn | null {
  if (pick.reason === "Own") return null;
  return {
    reason: pick.reason,
    path: pick.path.map(stepName),
    text_excerpt: pick.text,
  };
}

/** The frame's property names are snake case; a place records CSS property names. */
function stylesOf(styles: ComputedStyles): Record<string, string> {
  return Object.fromEntries(Object.entries(styles).map(([name, value]) => [name.replaceAll("_", "-"), value]));
}

/** What the quote line calls the element: its role (or tag) and its accessible name or text, “Button “Pay””. */
function labelOf(pick: DesignPick): string {
  const kind = pick.role !== "" ? pick.role : pick.tag;
  const words = pick.name.trim() !== "" ? pick.name.trim() : pick.text.trim();
  return words === "" ? `<${pick.tag}>` : `${kind.charAt(0).toUpperCase()}${kind.slice(1)} “${words}”`;
}

/** What the frame reported about the element of `pick`, as a place records it. */
function pickDetails(pick: DesignPick, viewport: DesignViewport): DesignPlaceDetails {
  return {
    bounds: pick.bounds,
    viewport,
    styles: stylesOf(pick.styles),
    role: pick.role,
    name: pick.name,
  };
}

/** The place `pick` makes on `screen` of `specificationId`. */
export function pickedPlace(pick: DesignPick, specificationId: string, screen: PlaceScreen): PickedPlace {
  const { path, revision, viewport, node } = screen;
  const details = pickDetails(pick, viewport);
  const label = labelOf(pick);
  return {
    offset: pick.offset,
    tag: pick.tag,
    input: {
      target: { Element: { offset: pick.offset, stand_in: standInOf(pick) } },
      specification_id: specificationId,
      screen_path: path,
      screen_node: node,
      source_revision: revision,
      words: "",
      details,
    },
    kind: selectionKindOf(pick),
    label,
    reason: pick.reason,
    text: pick.text_only ? pick.content : null,
    styles: pick.styles,
  };
}

/** A point in the frame's CSS pixels. */
export interface FramePoint {
  x: number;
  y: number;
}

/**
 * A point pointed at on the shown design (SPEC-034 D8): a click with the pointing tool drops a
 * numbered pin there. The core anchors it on the element under the point, which the frame
 * reported as a pick; Style, Text and the parent control do not apply.
 */
export interface PointPlace {
  kind: "point";
  /** The place as the request sends it; its words are the dialog's field. */
  input: DesignPlaceInput;
  /** The point in the frame's CSS pixels, where the overlay draws its pin. */
  point: FramePoint;
  /** What the quote line calls it. */
  label: string;
}

/** The point `at` (the frame's CSS pixels) on the element of `pick`, on `screen` of `specificationId`. */
export function pointPlace(pick: DesignPick, at: FramePoint, specificationId: string, screen: PlaceScreen): PointPlace {
  const { path, revision, viewport, node } = screen;
  const point: DesignPoint = {
    x: at.x,
    y: at.y,
    viewport_width: viewport.width,
    viewport_height: viewport.height,
  };
  return {
    kind: "point",
    input: {
      target: { Point: { offset: pick.offset, stand_in: standInOf(pick), point } },
      specification_id: specificationId,
      screen_path: path,
      screen_node: node,
      source_revision: revision,
      words: "",
      details: pickDetails(pick, viewport),
    },
    point: at,
    label: `Point on ${labelOf(pick)}`,
  };
}

/**
 * An area drawn over the shown design (REQ-236.1): the core anchors it as the whole design with
 * its region (REQ-182.1). It has no element, so Style, Text and the parent control do not apply.
 */
export interface AreaPlace {
  kind: "area";
  /** The place as the request sends it; its words are the dialog's field. */
  input: DesignPlaceInput;
  /** The drawn rectangle in the frame's CSS pixels, where the overlay draws it. */
  box: DrawnBox;
  /** What the quote line calls it. */
  label: string;
}

/**
 * A screen selected with no element (SCN-490): the core anchors it as the whole design. It has no
 * element, so Style, Text and the parent control do not apply.
 */
export interface ScreenPlace {
  kind: "screen";
  /** The place as the request sends it; its words are the dialog's field. */
  input: DesignPlaceInput;
  /** What the quote line calls it. */
  label: string;
}

/** What the selection dialog is open on: an element, a point, an area or a whole screen. */
export type SelectedPlace = PickedPlace | PointPlace | AreaPlace | ScreenPlace;

/** The element `place` selects, or `null` for a point, an area or a whole screen. */
export function elementOf(place: SelectedPlace): PickedPlace | null {
  return place.kind === "point" || place.kind === "area" || place.kind === "screen" ? null : place;
}

/** The whole of `screen` of `specificationId` as a place. */
export function screenPlace(specificationId: string, screen: PlaceScreen): ScreenPlace {
  const { width, height } = screen.viewport;
  return {
    kind: "screen",
    input: {
      target: "Screen",
      specification_id: specificationId,
      screen_path: screen.path,
      screen_node: screen.node,
      source_revision: screen.revision,
      words: "",
      details: { bounds: { x: 0, y: 0, width, height }, viewport: screen.viewport, styles: {}, role: "", name: "" },
    },
    label: "Whole design",
  };
}

/** The area `box` (the frame's CSS pixels) drawn on `screen` of `specificationId`. */
export function areaPlace(box: DrawnBox, specificationId: string, screen: PlaceScreen): AreaPlace {
  const { path, revision, viewport, node } = screen;
  const region: Region = {
    x: box.x,
    y: box.y,
    width: box.width,
    height: box.height,
    viewport_width: viewport.width,
    viewport_height: viewport.height,
  };
  return {
    kind: "area",
    input: {
      target: { Area: { region } },
      specification_id: specificationId,
      screen_path: path,
      screen_node: node,
      source_revision: revision,
      words: "",
      details: { bounds: { ...box }, viewport, styles: {}, role: "", name: "" },
    },
    box,
    label: "Area",
  };
}

/**
 * Names a selection between picks: the same element, the same drawn area or the same whole screen,
 * on the same screen (and canvas node), has the same key.
 */
export function placeKey(place: SelectedPlace): string {
  const screen = `${place.input.screen_path}\u0000${place.input.screen_node ?? ""}`;
  if (place.kind === "screen") return `${screen}\u0000screen`;
  if (place.kind === "point") return `${screen}\u0000point:${String(place.point.x)},${String(place.point.y)}`;
  if (place.kind !== "area") return `${screen}\u0000element:${String(place.offset)}`;
  const { x, y, width, height } = place.box;
  return `${screen}\u0000area:${String(x)},${String(y)},${String(width)},${String(height)}`;
}

/** Whether `place` (kept or selected) is on the screen `path` (and canvas `node`). */
export function onScreenOf(place: Pick<DesignPlaceInput, "screen_path" | "screen_node">, path: string, node: string | null): boolean {
  return place.screen_path === path && place.screen_node === node;
}

/** The region of an area place, or `null` for any other place. */
export function areaRegion(input: Pick<DesignPlaceInput, "target">): Region | null {
  const { target } = input;
  return typeof target === "object" && "Area" in target ? target.Area.region : null;
}

/** The point of a point place, or `null` for any other place. */
export function placePoint(input: Pick<DesignPlaceInput, "target">): DesignPoint | null {
  const { target } = input;
  return typeof target === "object" && "Point" in target ? target.Point.point : null;
}

/** Where a point is drawn on a design shown at `viewport`: only at the size it was pointed at. */
export function pointAt(point: DesignPoint, viewport: Pick<DesignViewport, "width" | "height">): FramePoint | null {
  if (point.x === null || point.y === null) return null;
  if (point.viewport_width !== viewport.width || point.viewport_height !== viewport.height) return null;
  return { x: point.x, y: point.y };
}

/** Where an area's region is drawn on a design shown at `viewport`: only at the size it was drawn at. */
export function regionBox(region: Region, viewport: Pick<DesignViewport, "width" | "height">): DrawnBox | null {
  if (region.viewport_width !== viewport.width || region.viewport_height !== viewport.height) return null;
  return drawnBox(region);
}

/** The offset of the element a place targets, or `null` for a place without one. */
export function elementOffset(input: Pick<DesignPlaceInput, "target">): number | null {
  const { target } = input;
  return typeof target === "object" && "Element" in target ? target.Element.offset : null;
}

/** Why a selection is a nearer element than the one clicked (REQ-179.4), or `null` when it is the clicked one. */
export function standInReason(reason: PlaceReason): string | null {
  switch (reason) {
    case "Own":
      return null;
    case "ScriptMade":
      return "made by the design’s script";
    case "BrowserAdded":
      return "added by the browser";
  }
}

/** A box in the frame's viewport that is drawn: it has a size. */
export interface DrawnBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** `bounds` as a drawn box, or `null` when the frame measured none. */
export function drawnBox(bounds: DesignBounds | null): DrawnBox | null {
  if (bounds === null || bounds.x === null || bounds.y === null || bounds.width === null || bounds.height === null) {
    return null;
  }
  return { x: bounds.x, y: bounds.y, width: bounds.width, height: bounds.height };
}

/** Where the selection is in the stage, and how much room the stage has, in CSS pixels. */
export interface DialogPlacement {
  anchor: { left: number; top: number; right: number; bottom: number };
  stage: { width: number; height: number };
  /** Room kept free at the stage's bottom edge (the tray). */
  reservedBottom: number;
}

/** The gap between the element and its dialog. */
const dialogGap = 8;
/** The room the dialog keeps at the stage's edges. */
export const dialogMargin = 8;

/** Which side of the element the selection dialog went to. */
export type DialogSide = "below" | "above";

/**
 * Where the selection dialog goes (design §24): under the element at its left edge, inside the
 * stage; above the element when there is no room below, and as low as fits when there is none
 * above either. `side` is the side the dialog already has for this element: the dialog keeps it
 * when its size changes (Discuss opens the field), so it does not jump across the element; below,
 * a taller dialog rises only as far as it must to stay inside the stage.
 */
export function dialogPosition(
  placement: DialogPlacement,
  size: { width: number; height: number },
  side: DialogSide | null = null,
): { left: number; top: number; side: DialogSide } {
  const { anchor, stage, reservedBottom } = placement;
  const left = Math.max(dialogMargin, Math.min(anchor.left, stage.width - size.width - dialogMargin));
  const room = stage.height - reservedBottom;
  const below = anchor.bottom + dialogGap;
  const above = anchor.top - dialogGap - size.height;
  const lowest = Math.max(dialogMargin, room - size.height - dialogMargin);
  const fitsBelow = below + size.height + dialogMargin <= room;
  // Whichever side it has, the dialog stays inside the stage, also when the element is scrolled out of it.
  const inside = (top: number) => Math.max(dialogMargin, Math.min(top, lowest));
  if (side === "below" || (side === null && fitsBelow)) return { left, top: inside(below), side: "below" };
  if (side === "above" || above >= dialogMargin) return { left, top: inside(above), side: "above" };
  return { left, top: lowest, side: "below" };
}
