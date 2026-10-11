/**
 * Panel moves by FLIP (SPEC-015 DD-02, REQ-097.4, REQ-098.4): the caller notes where the moving
 * regions are drawn now (`first`), applies the final layout once, and `play` measures the regions
 * there and animates only their `transform` from the old position to the new one with the Web
 * Animations API. The document frame is therefore laid out once, at its final size. Both reads
 * happen outside animation frames: `first` in the event that asks for the move, `play` in the
 * layout effect that follows it. A move asked for while one runs starts from where the regions are
 * drawn at that moment, so it reverses smoothly. The durations and the curve are the motion
 * tokens (theme/tokens.css), which are zero under reduced motion: the move is then instant.
 */

/** Where each moving region is drawn, by its element. */
export type RegionPositions = ReadonlyMap<HTMLElement, number>;

/** The motion tokens a move uses. */
export type MoveDuration = "--dur-panel" | "--dur-slow";

/** A CSS time token (`200ms`, `0.2s`) in milliseconds; `0` for anything else. */
export function tokenMilliseconds(value: string): number {
  const text = value.trim();
  const match = /^(-?\d*\.?\d+)(ms|s)$/.exec(text);
  if (match === null) return 0;
  const amount = Number(match[1]);
  return match[2] === "s" ? amount * 1000 : amount;
}

/** The horizontal offset a region needs to be drawn where it was: `first - last`, or `null` for none. */
export function flipOffset(first: number, last: number): number | null {
  const offset = first - last;
  return Math.abs(offset) < 0.5 ? null : offset;
}

/** The left edges at which `elements` are drawn now, including any move in progress. */
export function first(elements: ReadonlyArray<HTMLElement | null>): RegionPositions {
  const positions = new Map<HTMLElement, number>();
  for (const element of elements) {
    if (element !== null) positions.set(element, element.getBoundingClientRect().left);
  }
  return positions;
}

/**
 * Animates each region of `positions` from where it was drawn to where the final layout put it.
 * Runs in a layout effect after the final layout was applied; a running move of the same region is
 * replaced. The animation adds to the region's own transform (an unpinned region's slide-out), so
 * it ends exactly at the layout's position.
 */
export function play(positions: RegionPositions, duration: MoveDuration): void {
  const style = getComputedStyle(document.documentElement);
  const milliseconds = tokenMilliseconds(style.getPropertyValue(duration));
  const easing = style.getPropertyValue("--ease-move").trim() || "linear";
  const offsets: [HTMLElement, number][] = [];
  for (const element of positions.keys()) {
    for (const animation of element.getAnimations()) animation.cancel();
  }
  // One read of the final layout for every region, before any animation starts. A region inside
  // another moving region already moves with it, so it animates only the difference.
  for (const [element, before] of positions) {
    const carried = offsets.find(([ancestor]) => ancestor.contains(element))?.[1] ?? 0;
    const own = flipOffset(before - carried, element.getBoundingClientRect().left);
    if (own !== null) offsets.push([element, own]);
  }
  if (milliseconds === 0) return;
  for (const [element, offset] of offsets) {
    element.animate(
      [
        { transform: `translateX(${String(offset)}px)`, visibility: "visible" },
        { transform: "translateX(0)", visibility: "visible" },
      ],
      { duration: milliseconds, easing, composite: "add" },
    );
  }
}
