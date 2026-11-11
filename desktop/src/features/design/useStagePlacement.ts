import { type DependencyList, type RefObject, useLayoutEffect, useState } from "react";

/** Where the design's frame is in the stage and how much of the stage the floating Discussions panel covers. */
export interface StagePlacement {
  /** The frame box's top left corner in the stage's own pixels. */
  origin: { left: number; top: number };
  stage: { width: number; height: number };
  /** The stage's edges covered by the floating Discussions panel, in CSS pixels. */
  covered: { left: number; right: number };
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
    const panel = document.getElementById("shell-panel");
    const measure = () => {
      const box = frameBox.current?.getBoundingClientRect();
      const area = stage.current?.getBoundingClientRect();
      if (box === undefined || area === undefined) return;
      const covered = { left: 0, right: 0 };
      const body = panel?.offsetParent;
      if (panel?.dataset.state === "overlay" && body instanceof HTMLElement) {
        // Use the settled edge. Drag and panel animations must not move the design controls.
        const left = body.getBoundingClientRect().left + panel.offsetLeft;
        if (panel.dataset.side === "left") {
          covered.left = Math.max(0, Math.min(area.width, left + panel.offsetWidth - area.left));
        } else {
          covered.right = Math.max(0, Math.min(area.width, area.right - left));
        }
      }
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
        previous.covered.left === next.covered.left &&
        previous.covered.right === next.covered.right
          ? previous
          : next,
      );
    };
    measure();
    if (panel === null) return;
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    const placementObserver = new MutationObserver(measure);
    placementObserver.observe(panel, { attributes: true, attributeFilter: ["data-state", "data-side"] });
    return () => {
      observer.disconnect();
      placementObserver.disconnect();
    };
  }, measureOn); // eslint-disable-line react-hooks/exhaustive-deps
  return placement;
}
