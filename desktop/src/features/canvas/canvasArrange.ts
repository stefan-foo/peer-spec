import type { ArrangeEdit } from "../../generated/bindings";
import type { Box, Point } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/**
 * Arranging the canvas as the interface draws and writes it (SPEC-024 REQ-234, design §22): a
 * move or resize in progress is a draft, drawn by displacing the model's boxes, and becomes
 * arrangement edits on release. Pure.
 */

/** The smallest width or height a resize leaves a node, in canvas pixels. */
export const minimumNodeSize = 40;

/** How far the pointer moves before a press on a label or handle becomes a drag, in CSS pixels. */
export const dragThreshold = 3;

/** A move or resize being dragged, drawn before it is written. */
export type ArrangeDraft =
  | { kind: "move"; ids: readonly string[]; dx: number; dy: number }
  | { kind: "resize"; id: string; width: number; height: number };

/** Whether `inner` lies wholly in `outer`. */
export function contains(outer: Box, inner: Box): boolean {
  return (
    inner.x >= outer.x &&
    inner.y >= outer.y &&
    inner.x + inner.width <= outer.x + outer.width &&
    inner.y + inner.height <= outer.y + outer.height
  );
}

/** Whether canvas point `point` lies in `box`. */
export function inside(point: Point, box: Box): boolean {
  return (
    point.x >= box.x && point.x <= box.x + box.width && point.y >= box.y && point.y <= box.y + box.height
  );
}

/**
 * The nodes a move of `ids` takes along: the nodes themselves and, for each section among them,
 * the canvas's own nodes lying wholly inside it (design §22: a section drag moves its screens).
 */
export function movedNodes(model: CanvasModel, ids: Iterable<string>): string[] {
  const moved = new Set<string>();
  const sectionIds = new Set(model.sections.map((section) => section.id));
  for (const id of ids) {
    if (!model.ownNodes.has(id)) continue;
    moved.add(id);
    const box = model.boxes.get(id);
    if (!sectionIds.has(id) || box === undefined) continue;
    for (const other of model.ownNodes) {
      const otherBox = model.boxes.get(other);
      if (other !== id && otherBox !== undefined && contains(box, otherBox)) moved.add(other);
    }
  }
  return [...moved];
}

/** The size a resize from `box` by the pointer's travel (`dx`, `dy` in canvas pixels) leaves. */
export function resizedSize(box: Box, dx: number, dy: number): { width: number; height: number } {
  return {
    width: Math.max(minimumNodeSize, Math.round(box.width + dx)),
    height: Math.max(minimumNodeSize, Math.round(box.height + dy)),
  };
}

function draftBox(box: Box, id: string, draft: ArrangeDraft): Box {
  if (draft.kind === "move") {
    return draft.ids.includes(id)
      ? { ...box, x: Math.round(box.x + draft.dx), y: Math.round(box.y + draft.dy) }
      : box;
  }
  return draft.id === id ? { ...box, width: draft.width, height: draft.height } : box;
}

/** The model as `draft` leaves it: the canvas's own nodes moved or resized; the Components section stays. */
export function displaced(model: CanvasModel, draft: ArrangeDraft | null): CanvasModel {
  if (draft === null) return model;
  const place = <T extends { id: string; box: Box }>(item: T): T => {
    if (!model.ownNodes.has(item.id)) return item;
    const box = draftBox(item.box, item.id, draft);
    return box === item.box ? item : { ...item, box };
  };
  const boxes = new Map(model.boxes);
  for (const id of model.ownNodes) {
    const box = boxes.get(id);
    if (box !== undefined) boxes.set(id, draftBox(box, id, draft));
  }
  let labels = model.labels;
  if (draft.kind === "resize") {
    const label = model.labels.get(draft.id);
    if (label !== undefined) {
      labels = new Map(labels).set(draft.id, {
        ...label,
        detail: `${String(draft.width)} × ${String(draft.height)}`,
      });
    }
  }
  return {
    ...model,
    sections: model.sections.map(place),
    screens: model.screens.map(place),
    standIns: model.standIns.map(place),
    boxes,
    labels,
  };
}

/** The arrangement edits that write `draft` (one batch, one history entry). */
export function draftEdits(model: CanvasModel, draft: ArrangeDraft): ArrangeEdit[] {
  if (draft.kind === "resize") {
    return [{ ResizeNode: { id: draft.id, width: draft.width, height: draft.height } }];
  }
  return draft.ids.flatMap((id): ArrangeEdit[] => {
    const box = model.boxes.get(id);
    if (box === undefined) return [];
    const moved = draftBox(box, id, draft);
    return [{ MoveNode: { id, x: moved.x, y: moved.y } }];
  });
}

/** Whether `draft` changes anything: a move of whole pixels, or another size. */
export function draftChanges(model: CanvasModel, draft: ArrangeDraft): boolean {
  if (draft.kind === "move") return Math.round(draft.dx) !== 0 || Math.round(draft.dy) !== 0;
  const box = model.boxes.get(draft.id);
  return (
    box !== undefined && (Math.round(box.width) !== draft.width || Math.round(box.height) !== draft.height)
  );
}

/** The topmost of `ids` whose box holds canvas point `point` (the last drawn wins). */
export function nodeAt(model: CanvasModel, ids: Iterable<string>, point: Point): string | null {
  let hit: string | null = null;
  for (const id of ids) {
    const box = model.boxes.get(id);
    if (box !== undefined && inside(point, box)) hit = id;
  }
  return hit;
}
