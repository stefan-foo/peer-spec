/**
 * Comment anywhere (SPEC-015 REQ-090, DD-05): what the renderer frame reports when the person points
 * at a word, an element, a diagram or a selection, and where in the content surface's scroll content
 * that target lies. The core has checked each payload against the renderer protocol; this module
 * reads it into types. The selection is the same span/offset selection any rendered selection has,
 * so `resolve_rendered_selection` turns it into exact source without a separate anchor path.
 */
import type { DiscussionComposerMode, RenderedSelection } from "../../generated/bindings";

/** The pointer modes: C, A and E. Edit is the composer's Agent mode. */
export type PointerMode = "comment" | "ask" | "edit";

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
}

/** The reader's text selection outside pointer mode, for the bar that offers Comment, Ask and Edit. */
export interface SelectedPassage {
  selection: RenderedSelection;
  rect: TargetRect | null;
}

const pointerModes: readonly PointerMode[] = ["comment", "ask", "edit"];
const targetKinds: readonly CommentTargetKind[] = ["word", "selection", "element", "diagram"];

/** The composer mode a pointer mode opens: Edit asks the agent to change the specification. */
export function composerModeOf(mode: PointerMode): DiscussionComposerMode {
  return mode === "edit" ? "agent" : mode;
}

/** The pointer mode a key chooses (C, A or E, either case), or `null` for any other key. */
export function pointerModeOfKey(key: string): PointerMode | null {
  return pointerModes.find((mode) => mode[0] === key.toLowerCase() && key.length === 1) ?? null;
}

/** A pointer mode a payload names, `null` for none, or `undefined` when the value names no mode. */
export function parsePointerMode(value: unknown): PointerMode | null | undefined {
  if (value === null) return null;
  return pointerModes.find((mode) => mode === value);
}

function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

function finite(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function parseSelection(value: unknown): RenderedSelection | null {
  const start = finite(field(value, "startSpan"));
  const startOffset = finite(field(value, "startOffset"));
  const end = finite(field(value, "endSpan"));
  const endOffset = finite(field(value, "endOffset"));
  if (start === null || startOffset === null || end === null || endOffset === null) return null;
  return { start_span: start, start_offset: startOffset, end_span: end, end_offset: endOffset };
}

/**
 * The rectangle of a `viewportRectangle` (fractions of the frame's viewport) in the scroll content.
 * The frame is as tall as its document and lies at the content's origin (`hostScrolling.ts`), so a
 * fraction of the frame's size is a position in the content.
 */
function parseRect(value: unknown, frame: { width: number; height: number }): TargetRect | null {
  const x = finite(field(value, "x"));
  const y = finite(field(value, "y"));
  const width = finite(field(value, "width"));
  const height = finite(field(value, "height"));
  if (x === null || y === null || width === null || height === null) return null;
  return {
    left: x * frame.width,
    top: y * frame.height,
    width: width * frame.width,
    height: height * frame.height,
    frameWidth: frame.width,
  };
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
  return { mode, kind, selection, rect: parseRect(field(payload, "geometry"), frame) };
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
