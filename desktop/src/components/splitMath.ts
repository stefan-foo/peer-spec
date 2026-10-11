/**
 * Size rules of the split view, kept pure so keyboard and pointer resizing are tested without a
 * DOM. Sizes are CSS pixels along the split axis.
 */

/** The direction panes are laid out in: side by side, or stacked. */
export type SplitOrientation = "horizontal" | "vertical";

/** `size` limited to `min` and, when given, `max`. */
export function clampSize(size: number, min: number, max: number | undefined): number {
  const atLeastMin = Math.max(size, min);
  return max === undefined ? atLeastMin : Math.min(atLeastMin, max);
}

/** Pixels a divider moves per arrow key press, and with Shift held. */
export const keyStep = 10;
export const keyStepLarge = 50;

/**
 * The size a divider key press gives its controlled pane, or `undefined` when the key is not a
 * resize key for this orientation. Home and End move the controlled pane to its smallest and
 * largest size, Enter restores its default.
 */
export function sizeAfterKey(options: {
  key: string;
  shiftKey: boolean;
  orientation: SplitOrientation;
  direction: 1 | -1;
  size: number;
  min: number;
  max: number | undefined;
  defaultSize: number;
}): number | undefined {
  const { key, shiftKey, orientation, direction, size, min, max, defaultSize } = options;
  const toEnd = orientation === "horizontal" ? "ArrowRight" : "ArrowDown";
  const toStart = orientation === "horizontal" ? "ArrowLeft" : "ArrowUp";
  const step = shiftKey ? keyStepLarge : keyStep;
  if (key === toEnd) return clampSize(size + direction * step, min, max);
  if (key === toStart) return clampSize(size - direction * step, min, max);
  if (key === "Home") return min;
  if (key === "End") return max ?? size;
  if (key === "Enter") return clampSize(defaultSize, min, max);
  return undefined;
}

/** The controlled pane's size after the divider moved `delta` pixels from where a drag began. */
export function sizeAfterDrag(options: {
  startSize: number;
  delta: number;
  direction: 1 | -1;
  min: number;
  max: number | undefined;
}): number {
  const { startSize, delta, direction, min, max } = options;
  return clampSize(startSize + direction * delta, min, max);
}
