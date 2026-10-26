import { type RefObject, useLayoutEffect, useState } from "react";

import type { Room } from "./designSizes";

/**
 * The size of `element` as it is laid out, measured before paint and again on every resize;
 * `null` until it is mounted. With `insidePadding` the element's padding is taken off. A change of
 * `remeasureOn` measures again (the element changed, or its padding did without a resize).
 */
export function useRoom(
  element: RefObject<HTMLElement | null>,
  { insidePadding = false, remeasureOn = null }: { insidePadding?: boolean; remeasureOn?: unknown } = {},
): Room | null {
  const [room, setRoom] = useState<Room | null>(null);
  useLayoutEffect(() => {
    const measured = element.current;
    if (measured === null) return;
    const measure = () => {
      let { width, height } = measured.getBoundingClientRect();
      if (insidePadding) {
        const style = getComputedStyle(measured);
        width = Math.max(0, width - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight));
        height = Math.max(0, height - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom));
      }
      setRoom((current) => (current?.width === width && current.height === height ? current : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(measured);
    return () => {
      observer.disconnect();
    };
  }, [element, insidePadding, remeasureOn]);
  return room;
}
