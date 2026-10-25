import { type DependencyList, type RefObject, useLayoutEffect, useState } from "react";

/** Where the design's frame is in the stage and how much of the stage the floating Discussions panel covers. */
export interface StagePlacement {
  /** The frame box's top left corner in the stage's own pixels. */
  origin: { left: number; top: number };
  stage: { width: number; height: number };
  /** The width at the stage's right edge that the floating Discussions panel covers. */
  covered: number;
}

/**
 * Measures the stage for what is placed over the design (the selection dialog, the text field, the
 * side panel and the tray): again when `measureOn` changes and when the Discussions panel resizes.
 * The Discussions panel floats over the design in design mode; what is placed keeps clear of it.
 */
export function useStagePlacement(
  frameBox: RefObject<HTMLElement | null>,
  stage: RefObject<HTMLElement | null>,
  measureOn: DependencyList,
): StagePlacement | null {
  const [placement, setPlacement] = useState<StagePlacement | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const box = frameBox.current?.getBoundingClientRect();
      const area = stage.current?.getBoundingClientRect();
      if (box === undefined || area === undefined) return;
      const panel = document.getElementById("shell-panel");
      const panelBox = panel === null || panel.dataset.state !== "overlay" ? null : panel.getBoundingClientRect();
      const covered = panelBox === null ? 0 : Math.max(0, Math.min(area.width, area.right - panelBox.left));
      const next = {
        origin: { left: box.left - area.left, top: box.top - area.top },
        stage: { width: area.width, height: area.height },
        covered,
      };
      setPlacement((previous) =>
        previous !== null &&
        previous.origin.left === next.origin.left &&
        previous.origin.top === next.origin.top &&
        previous.stage.width === next.stage.width &&
        previous.stage.height === next.stage.height &&
        previous.covered === next.covered
          ? previous
          : next,
      );
    };
    measure();
    const panel = document.getElementById("shell-panel");
    if (panel === null) return;
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    return () => {
      observer.disconnect();
    };
  }, measureOn); // eslint-disable-line react-hooks/exhaustive-deps
  return placement;
}
