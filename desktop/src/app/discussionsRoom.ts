import { useEffect, useState } from "react";

import { discussionsPaneMinimum } from "../features/discussions/DiscussionsPanel";

/** The narrowest the reader is laid out (DESIGN.md, Reader). */
export const readerMinimum = 360;
/** The sidebar's width limits (Swift: `navigationSplitViewColumnWidth`). */
export const sidebarMinimum = 250;
export const sidebarMaximum = 440;
/** The width of one split divider. */
const dividerWidth = 1;

/** The width the reader and the open Discussions pane need together, divider included. */
export const contentWithDiscussionsMinimum = readerMinimum + dividerWidth + discussionsPaneMinimum;

/**
 * Whether the sidebar at its narrowest still leaves the reader and the Discussions pane their
 * minimum widths in a window `windowWidth` wide. The window minimum (900) fits the reader and the
 * pane without the sidebar, so while Discussions is open the sidebar gives way when there is not
 * room for both.
 */
export function sidebarFitsBesideDiscussions(windowWidth: number): boolean {
  return windowWidth >= sidebarMinimum + dividerWidth + contentWithDiscussionsMinimum;
}

/** The widest the sidebar may be while Discussions is open, so the pane keeps its minimum. */
export function sidebarMaximumBesideDiscussions(windowWidth: number): number {
  return Math.max(
    sidebarMinimum,
    Math.min(sidebarMaximum, windowWidth - dividerWidth - contentWithDiscussionsMinimum),
  );
}

/** The window's inner width, kept current while the window is resized. */
export function useWindowWidth(): number {
  const [width, setWidth] = useState(window.innerWidth);
  useEffect(() => {
    const update = (): void => {
      setWidth(window.innerWidth);
    };
    window.addEventListener("resize", update);
    return () => {
      window.removeEventListener("resize", update);
    };
  }, []);
  return width;
}
