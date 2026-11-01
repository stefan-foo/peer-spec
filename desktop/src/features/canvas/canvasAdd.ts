import { type Box, boundsOf } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/**
 * Where Add puts a new node of the canvas (SPEC-024 REQ-237.4): next to the selected screen, inside
 * the selected section, at the middle of the view, or to the right of everything, never over a node
 * of the canvas file. Pure, in canvas coordinates.
 */

/** The space kept between a new node and its neighbours, in CSS pixels. */
export const addGap = 80;

/** Where a new screen goes inside a section, from its top-left corner (clear of its title). */
const sectionInset = { x: 40, y: 64 };

/** A new section's smallest size, in CSS pixels. */
const sectionSize = { width: 960, height: 720 } as const;

/** A new screen's size when the canvas has no screen to take it from (a phone). */
const defaultScreenSize = { width: 393, height: 852 } as const;

function overlaps(a: Box, b: Box): boolean {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

function inside(inner: Box, outer: Box): boolean {
  return (
    inner.x >= outer.x &&
    inner.y >= outer.y &&
    inner.x + inner.width <= outer.x + outer.width &&
    inner.y + inner.height <= outer.y + outer.height
  );
}

/** The size a new screen gets: that of the canvas's first screen, else a phone's. */
export function newScreenSize(model: CanvasModel): { width: number; height: number } {
  const first = model.screens.find((screen) => model.ownNodes.has(screen.id));
  return first === undefined
    ? defaultScreenSize
    : { width: Math.round(first.box.width), height: Math.round(first.box.height) };
}

/** The size a section must have to hold a screen of `size` at its inset. */
function holding(size: { width: number; height: number }): { width: number; height: number } {
  return {
    width: sectionInset.x * 2 + size.width,
    height: sectionInset.y + sectionInset.x + size.height,
  };
}

/** A new section's size: large enough to hold a new screen of the canvas (`newScreenSize`). */
export function newSectionSize(model: CanvasModel): { width: number; height: number } {
  const screen = holding(newScreenSize(model));
  return {
    width: Math.max(sectionSize.width, screen.width),
    height: Math.max(sectionSize.height, screen.height),
  };
}

/** What the new node goes by: the selected screen, the selected section, or nothing. */
export type AddNear = { kind: "screen"; box: Box } | { kind: "section"; box: Box } | null;

/**
 * The top-left corner for a new node of `size` on `model`: right of `near`'s screen, inside
 * `near`'s section, centred in `view` (the canvas area on screen) when that is free, else right of
 * the canvas's nodes. A spot taken by a node moves right past it. `section` says the new node is a
 * section, which keeps clear of every node; a screen may sit wholly inside a section, never across
 * its edge.
 */
export function freePlace(
  model: CanvasModel,
  size: { width: number; height: number },
  near: AddNear,
  view: Box | null,
  section = false,
): { x: number; y: number } {
  const obstacles = [...model.ownNodes].flatMap((id) => {
    const box = model.boxes.get(id);
    const holds = !section && model.sections.some((candidate) => candidate.id === id);
    return box === undefined ? [] : [{ ...box, holds }];
  });
  const blocked = (box: Box) =>
    obstacles.filter((obstacle) => overlaps(box, obstacle) && !(obstacle.holds && inside(box, obstacle)));
  const clear = (x: number, y: number) => {
    let box: Box = { x, y, ...size };
    // Each step moves past the rightmost node it overlaps, so this ends.
    for (let tries = 0; tries <= obstacles.length; tries += 1) {
      const hit = blocked(box);
      if (hit.length === 0) break;
      box = { ...box, x: Math.max(...hit.map((obstacle) => obstacle.x + obstacle.width)) + addGap };
    }
    return { x: Math.round(box.x), y: Math.round(box.y) };
  };
  if (near?.kind === "screen") return clear(near.box.x + near.box.width + addGap, near.box.y);
  if (near?.kind === "section") return clear(near.box.x + sectionInset.x, near.box.y + sectionInset.y);
  if (view !== null) {
    const centred = {
      x: view.x + (view.width - size.width) / 2,
      y: view.y + (view.height - size.height) / 2,
    };
    if (blocked({ ...centred, ...size }).length === 0) {
      return { x: Math.round(centred.x), y: Math.round(centred.y) };
    }
  }
  const content = boundsOf(obstacles);
  return content === null ? { x: 0, y: 0 } : clear(content.x + content.width + addGap, content.y);
}

/**
 * A new screen of `size` inside section `id` (box `section`): placed at the section's inset, right
 * of the screens already inside it, and the section's size grown so it holds the screen (`null`
 * when it already does). Both go in one arrangement edit, so the screen never lands outside.
 */
export function placeInSection(
  model: CanvasModel,
  size: { width: number; height: number },
  id: string,
  section: Box,
): { place: { x: number; y: number }; grown: { width: number; height: number } | null } {
  // The section grows to hold the screen, so it does not push the screen out.
  const others: CanvasModel = {
    ...model,
    ownNodes: new Set([...model.ownNodes].filter((node) => node !== id)),
  };
  const place = freePlace(others, size, { kind: "section", box: section }, null);
  const width = Math.max(section.width, place.x + size.width + sectionInset.x - section.x);
  const height = Math.max(section.height, place.y + size.height + sectionInset.x - section.y);
  return {
    place,
    grown:
      width === section.width && height === section.height
        ? null
        : { width: Math.ceil(width), height: Math.ceil(height) },
  };
}
