/**
 * The height rules of the composer's text input (`conversations-review.md` §6.1): it grows with its
 * text from two lines (one while the skill popup is open) to fifteen, then scrolls.
 */
export const minimumLines = 2;
export const minimumLinesWithPopup = 1;
export const maximumLines = 15;

/**
 * The input's height in pixels for text that needs `contentHeight` (its scroll height without the
 * padding), given the line height and the vertical padding of both edges.
 */
export function composerHeight(
  contentHeight: number,
  lineHeight: number,
  verticalPadding: number,
  popupOpen: boolean,
): number {
  const lines = Math.ceil((contentHeight - 0.5) / lineHeight);
  const clamped = Math.min(maximumLines, Math.max(popupOpen ? minimumLinesWithPopup : minimumLines, lines));
  return clamped * lineHeight + verticalPadding;
}
