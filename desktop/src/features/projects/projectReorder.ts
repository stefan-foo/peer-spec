/**
 * Where a dragged project row lands, as the native sidebar decides it (`CatalogTreeView.swift`):
 * drops are insertion gaps between projects, never nesting. On a project's own row the upper
 * half inserts before it and the lower half after; below the row, inside the expanded project,
 * the drop goes after the project. The core turns the gap into the saved order
 * (`moved_manual_order`); this only measures the pointer.
 */

/** Vertical extent of one project in the tree, in the same coordinates as the pointer. */
export interface ProjectBounds {
  /** Top of the project's row. */
  top: number;
  /** Bottom of the project's own row, above its children. */
  headerBottom: number;
  /** Bottom of the project including its expanded children. */
  bottom: number;
}

/** The insertion gap, 0 to `projects.length`, for a pointer at `y`. */
export function dropGap(projects: readonly ProjectBounds[], y: number): number {
  for (const [index, project] of projects.entries()) {
    if (y < project.top + (project.headerBottom - project.top) / 2) {
      return index;
    }
    if (y < project.bottom) {
      return index + 1;
    }
  }
  return projects.length;
}

/** Where the insertion line is drawn for `gap`: the top of the next project, or the end of the last. */
export function gapPosition(projects: readonly ProjectBounds[], gap: number): number {
  const next = projects[gap];
  if (next !== undefined) {
    return next.top;
  }
  return projects.at(-1)?.bottom ?? 0;
}

/** Whether dropping the project at `sourceIndex` into `gap` changes the order. */
export function changesOrder(sourceIndex: number, gap: number): boolean {
  return gap !== sourceIndex && gap !== sourceIndex + 1;
}

/**
 * The gap for the keyboard alternative: one place up or down, or `undefined` at the end of the
 * list. The same gaps the pointer uses, so one core call serves both.
 */
export function stepGap(
  sourceIndex: number,
  projectCount: number,
  direction: "up" | "down",
): number | undefined {
  if (direction === "up") {
    return sourceIndex > 0 ? sourceIndex - 1 : undefined;
  }
  return sourceIndex < projectCount - 1 ? sourceIndex + 2 : undefined;
}
