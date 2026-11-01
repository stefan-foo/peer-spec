/**
 * The height rules of the composer's text input (`conversations-review.md` §6.1): it grows with its
 * text from three lines to fifteen, then scrolls.
 */
export const minimumLines = 3;
export const maximumLines = 15;

/**
 * The input's height in pixels for text that needs `contentHeight` (its scroll height without the
 * padding), given the line height and the vertical padding of both edges, and whether the text
 * needs more than the most lines and so scrolls. Below that the input must not scroll: a fractional
 * line height (13 px at 1.3) leaves the height a fraction of a pixel under the rounded scroll height.
 */
export function composerHeight(
  contentHeight: number,
  lineHeight: number,
  verticalPadding: number,
): { height: number; scrolls: boolean } {
  const lines = Math.ceil((contentHeight - 0.5) / lineHeight);
  const clamped = Math.min(maximumLines, Math.max(minimumLines, lines));
  return { height: clamped * lineHeight + verticalPadding, scrolls: lines > maximumLines };
}
