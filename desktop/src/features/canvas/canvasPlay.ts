import type { CanvasStep, DesignBounds } from "../../generated/bindings";
import type { Box } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/**
 * What Play shows of a canvas (SPEC-024 REQ-233, design §21): where it starts, the screens of the
 * flow named above the shown screen, and the steps leaving it. Pure functions of the canvas model.
 */

/** The screen Play starts on: the canvas's start screen when it shows a design, else the first screen that does. */
export function playStart(model: CanvasModel): string | null {
  const start = model.start;
  if (start !== null && model.screens.some((screen) => screen.id === start)) return start;
  return model.screens[0]?.id ?? null;
}

function centreWithin(box: Box, section: Box): boolean {
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  return (
    x >= section.x && x <= section.x + section.width && y >= section.y && y <= section.y + section.height
  );
}

/** The id of the smallest section holding the centre of node `id`, or `null` outside every section. */
function sectionOf(model: CanvasModel, id: string): string | null {
  const box = model.boxes.get(id);
  if (box === undefined) return null;
  let found: { id: string; area: number } | null = null;
  for (const section of model.sections) {
    const area = section.box.width * section.box.height;
    if (centreWithin(box, section.box) && (found === null || area < found.area))
      found = { id: section.id, area };
  }
  return found?.id ?? null;
}

/** One screen of the flow named above the shown screen. */
export interface FlowScreen {
  id: string;
  name: string;
  /** The state it shows (its node's fragment), which tells apart two screens of one design. */
  state: string | null;
  /** Play can show it: its file is a design. */
  playable: boolean;
}

/**
 * `screens` in reading order: rows of screens whose vertical extents overlap, top to bottom, each
 * left to right; so screens laid out side by side read as one row though their tops differ.
 */
function readingOrder<T extends { box: Box }>(screens: T[]): T[] {
  const rows: { bottom: number; screens: T[] }[] = [];
  for (const screen of [...screens].sort((a, b) => a.box.y - b.box.y || a.box.x - b.box.x)) {
    const row = rows.at(-1);
    if (row !== undefined && screen.box.y < row.bottom) {
      row.screens.push(screen);
      row.bottom = Math.max(row.bottom, screen.box.y + screen.box.height);
    } else {
      rows.push({ bottom: screen.box.y + screen.box.height, screens: [screen] });
    }
  }
  return rows.flatMap((row) => row.screens.sort((a, b) => a.box.x - b.box.x));
}

/**
 * The flow of screen `id` (REQ-233.1): the screens of its section (or, outside every section, the
 * screens outside every section) in reading order, by rows top to bottom, then left to right.
 */
export function flowOf(model: CanvasModel, id: string): FlowScreen[] {
  const section = sectionOf(model, id);
  const playable = new Set(model.screens.map((screen) => screen.id));
  return readingOrder(
    [...model.labels].flatMap(([screen, label]) => {
      const box = model.boxes.get(screen);
      return box !== undefined && sectionOf(model, screen) === section ? [{ id: screen, label, box }] : [];
    }),
  ).map(({ id: screen, label }) => ({
    id: screen,
    name: label.name,
    state: label.state,
    playable: playable.has(screen),
  }));
}

/** A step leaving the shown screen as Play offers it. */
export interface PlayStep {
  step: CanvasStep;
  /** The step's label, else its target's name: what its button says. */
  label: string;
  /** Play can show the target: its file is a design. */
  playable: boolean;
  /**
   * The step has no element to click on the screen: no start element, or one the screen did not
   * find or that has no visible size (the screen reports no box for either). Play lists it as a
   * button so every step stays reachable (design §21).
   */
  needsButton: boolean;
}

/**
 * The steps leaving screen `id`, with `starts` the screen's report of where their start elements
 * are (`StepBoxes`), or `null` before it reported; a step missing from a report was not sent to
 * the frame (its selector is too long), so it cannot be clicked either.
 */
export function playSteps(
  model: CanvasModel,
  id: string,
  starts: ReadonlyMap<string, DesignBounds | null> | null,
): PlayStep[] {
  const playable = new Set(model.screens.map((screen) => screen.id));
  return model.steps
    .filter((step) => step.from_node === id)
    .map((step) => {
      const target = model.labels.get(step.to_node)?.name ?? null;
      const label = step.label !== null && step.label.length > 0 ? step.label : (target ?? "Missing screen");
      return {
        step,
        label,
        playable: playable.has(step.to_node),
        needsButton:
          step.start_element === null || (starts !== null && (starts.get(step.id) ?? null) === null),
      };
    });
}
