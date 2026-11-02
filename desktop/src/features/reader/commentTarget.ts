/**
 * Comment anywhere (SPEC-015 REQ-090, DD-05): what the renderer frame reports when the person points
 * at a word, an element, a diagram or a selection, and where in the content surface's scroll content
 * that target lies. The core has checked each payload against the renderer protocol; this module
 * reads it into types. The selection is the same span/offset selection any rendered selection has,
 * so `resolve_rendered_selection` turns it into exact source without a separate anchor path.
 */
import type { ComposerRecipient, DiagramPlace, RenderedSelection } from "../../generated/bindings";

/**
 * The pointer modes (SPEC-020 D3): C opens the composer to Chat, A to your agent. A mode is the
 * kind of the composer's To it opens with, as the renderer protocol names it.
 */
export type PointerMode = Extract<ComposerRecipient["kind"], "chat" | "own_agent">;

/** What a target is: a word, a dragged or keyed selection, the smallest element, or a whole diagram. */
export type CommentTargetKind = "word" | "selection" | "element" | "diagram";

/** A target's rectangle in the scroll content's CSS pixels, with the frame's width it must fit in. */
export interface TargetRect {
  left: number;
  top: number;
  width: number;
  height: number;
  frameWidth: number;
}

/** A target the person chose in the frame, in the mode to open the composer in. */
export interface CommentTarget {
  mode: PointerMode;
  kind: CommentTargetKind;
  selection: RenderedSelection;
  /** `null` when the frame could not measure the target. */
  rect: TargetRect | null;
  /**
   * The point or box pointed at on a diagram in Your agent mode (SPEC-034 D8); `null` for the
   * whole diagram and every other target.
   */
  diagramPlace: DiagramPlace | null;
}

/** The reader's text selection outside pointer mode, for the bar that offers Chat and Your agent. */
export interface SelectedPassage {
  selection: RenderedSelection;
  rect: TargetRect | null;
}

/**
 * The pointer modes with the key that chooses each, the name it carries in controls and what it
 * does, for tooltips.
 */
export const pointerModeChoices: ReadonlyArray<{
  mode: PointerMode;
  key: string;
  label: string;
  action: string;
}> = [
  { mode: "chat", key: "C", label: "Chat", action: "Discuss with the people here" },
  { mode: "own_agent", key: "A", label: "Your agent", action: "Ask your agent" },
];
const targetKinds: readonly CommentTargetKind[] = ["word", "selection", "element", "diagram"];

/** The pointer mode a key chooses (C or A, either case), or `null` for any other key. */
export function pointerModeOfKey(key: string): PointerMode | null {
  return pointerModeChoices.find((choice) => choice.key.toLowerCase() === key.toLowerCase())?.mode ?? null;
}

/** A pointer mode a payload names, `null` for none, or `undefined` when the value names no mode. */
export function parsePointerMode(value: unknown): PointerMode | null | undefined {
  if (value === null) return null;
  return pointerModeChoices.find((choice) => choice.mode === value)?.mode;
}

export function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

function finite(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/** The named fields of `value`, in order, or `null` unless every one is a finite number. */
function numbers(value: unknown, names: readonly string[]): number[] | null {
  const read = names.map((name) => finite(field(value, name)));
  return read.every((entry) => entry !== null) ? read : null;
}

function parseSelection(value: unknown): RenderedSelection | null {
  const read = numbers(value, ["startSpan", "startOffset", "endSpan", "endOffset"]);
  if (read === null) return null;
  const [start, startOffset, end, endOffset] = read as [number, number, number, number];
  return { start_span: start, start_offset: startOffset, end_span: end, end_offset: endOffset };
}

/**
 * The rectangle of a `viewportRectangle` (fractions of the frame's viewport) in the scroll content.
 * The frame is as tall as its document and lies at the content's origin (`hostScrolling.ts`), so a
 * fraction of the frame's size is a position in the content.
 */
export function parseRect(value: unknown, frame: { width: number; height: number }): TargetRect | null {
  const read = numbers(value, ["x", "y", "width", "height"]);
  if (read === null) return null;
  const [x, y, width, height] = read as [number, number, number, number];
  return {
    left: x * frame.width,
    top: y * frame.height,
    width: width * frame.width,
    height: height * frame.height,
    frameWidth: frame.width,
  };
}

/**
 * The place a `diagramPlace` payload names (fractions of the diagram, with its drawn size at zoom
 * 1): a point without a width and height, a box with both; `null` for none or a malformed one.
 */
export function parseDiagramPlace(value: unknown): DiagramPlace | null {
  const read = numbers(value, ["x", "y", "diagramWidth", "diagramHeight"]);
  if (read === null) return null;
  const [x, y, diagramWidth, diagramHeight] = read as [number, number, number, number];
  const size = { diagram_width: Math.round(diagramWidth), diagram_height: Math.round(diagramHeight) };
  const box = numbers(value, ["width", "height"]);
  if (box === null) {
    return field(value, "width") === null && field(value, "height") === null
      ? { Point: { x, y, ...size } }
      : null;
  }
  const [width, height] = box as [number, number];
  return { Box: { x, y, width, height, ...size } };
}

/** The target a `commentTarget` payload names, or `null` when it is not one. */
export function parseCommentTarget(
  payload: unknown,
  frame: { width: number; height: number },
): CommentTarget | null {
  const mode = parsePointerMode(field(payload, "mode"));
  const kind = targetKinds.find((candidate) => candidate === field(payload, "kind"));
  const selection = parseSelection(field(payload, "selection"));
  if (mode == null || kind === undefined || selection === null) return null;
  return {
    mode,
    kind,
    selection,
    rect: parseRect(field(payload, "geometry"), frame),
    diagramPlace: kind === "diagram" ? parseDiagramPlace(field(payload, "diagramPlace")) : null,
  };
}

/**
 * The selection a `sourceSelection` payload names: `null` when it cleared the selection, `undefined`
 * when it is not a payload of that message.
 */
export function parseSelectedPassage(
  payload: unknown,
  frame: { width: number; height: number },
): SelectedPassage | null | undefined {
  const selection = field(payload, "selection");
  if (selection === null) return null;
  const parsed = parseSelection(selection);
  if (parsed === null) return undefined;
  return { selection: parsed, rect: parseRect(field(payload, "geometry"), frame) };
}
