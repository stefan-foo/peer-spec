/**
 * What the interface makes of an element the person picked in a design (SPEC-024 REQ-179, design
 * §6, §24): the place it sends, the label and starters the selection dialog shows, and where the
 * overlay draws it. Pure; the core checks the pick and owns the anchor.
 */
import type {
  ComputedStyles,
  DesignBounds,
  DesignPick,
  DesignPlaceDetails,
  DesignPlaceInput,
  DesignViewport,
  PathStep,
  PlaceReason,
  StandIn,
} from "../../generated/bindings";
import designProtocol from "../../../../renderer/design/protocol.json";

/** The most places one request carries (REQ-179.1); the core's limit, read from the design protocol. */
export const maximumPlaces: number = designProtocol.limits.maximumPlaces;

/** What kind of element a selection is, which chooses its starters. */
export type SelectionKind = "button" | "text" | "container";

/** An element picked in the shown design. */
export interface PickedPlace {
  /** The start tag of the place in the revision on screen. */
  offset: number;
  /** The place as the request sends it; its words are the dialog's field. */
  input: DesignPlaceInput;
  kind: SelectionKind;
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
export function selectionKindOf(pick: DesignPick): SelectionKind {
  if (buttonTags.has(pick.tag) || pick.role === "button") return "button";
  return pick.text_only ? "text" : "container";
}

/** The three starters of each kind of selection (REQ-179.7); presentation text only. */
export const starters: Readonly<Record<SelectionKind, readonly [string, string, string]>> = {
  button: ["Make it the main action", "Make it less prominent", "Clearer label"],
  text: ["Shorter, clearer wording", "Make it stand out more", "Make it quieter"],
  container: ["Tighter spacing", "Clearer hierarchy", "Use the design’s own tokens"],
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

/** The place `pick` makes on the design `path` of `specificationId`, at `revision` and shown at `viewport`. */
export function pickedPlace(
  pick: DesignPick,
  specificationId: string,
  path: string,
  revision: string,
  viewport: DesignViewport,
): PickedPlace {
  const details: DesignPlaceDetails = {
    bounds: pick.bounds,
    viewport,
    styles: stylesOf(pick.styles),
    role: pick.role,
    name: pick.name,
  };
  const label = labelOf(pick);
  return {
    offset: pick.offset,
    input: {
      target: { Element: { offset: pick.offset, stand_in: standInOf(pick) } },
      specification_id: specificationId,
      screen_path: path,
      screen_node: null,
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

/**
 * Where the selection dialog goes (design §24): under the element at its left edge, inside the
 * stage; above the element when there is no room below, and as low as fits when there is none
 * above either.
 */
export function dialogPosition(
  placement: DialogPlacement,
  size: { width: number; height: number },
): { left: number; top: number } {
  const { anchor, stage, reservedBottom } = placement;
  const left = Math.max(dialogMargin, Math.min(anchor.left, stage.width - size.width - dialogMargin));
  const room = stage.height - reservedBottom;
  const below = anchor.bottom + dialogGap;
  const above = anchor.top - dialogGap - size.height;
  if (below + size.height + dialogMargin <= room) return { left, top: below };
  if (above >= dialogMargin) return { left, top: above };
  return { left, top: Math.max(dialogMargin, room - size.height - dialogMargin) };
}
