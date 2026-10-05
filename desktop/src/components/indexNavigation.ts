/**
 * Keyboard movement through an ordered set of items, shared by the segmented control and the
 * selectable list. Pure so the key rules are tested without a DOM.
 */

/** Which arrow keys move through the items: only up and down, or all four. */
export type NavigationAxes = "vertical" | "both";

/** Options that differ between the controls using {@link nextIndexForKey}. */
export interface NavigationOptions {
  axes: NavigationAxes;
  /** Whether moving past either end continues at the other end. */
  wrap: boolean;
}

/**
 * The index a navigation key moves to, or `undefined` when `key` is not a navigation key for these
 * options or `count` is zero (the caller then leaves the key to the browser).
 *
 * `index` is the current index, or -1 when nothing is current; then a forward key lands on the
 * first item and a backward key on the last.
 */
export function nextIndexForKey(
  key: string,
  index: number,
  count: number,
  options: NavigationOptions,
): number | undefined {
  if (count <= 0) return undefined;
  const last = count - 1;
  const forward = key === "ArrowDown" || (options.axes === "both" && key === "ArrowRight");
  const backward = key === "ArrowUp" || (options.axes === "both" && key === "ArrowLeft");
  if (key === "Home") return 0;
  if (key === "End") return last;
  if (forward) {
    if (index < 0) return 0;
    if (index < last) return index + 1;
    return options.wrap ? 0 : last;
  }
  if (backward) {
    if (index < 0) return last;
    if (index > 0) return index - 1;
    return options.wrap ? last : 0;
  }
  return undefined;
}
