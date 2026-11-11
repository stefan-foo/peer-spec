import { tokenMilliseconds } from "../../app/panelMotion";
import type { RegionSide } from "../../app/windowLayout";

/** Slides an element in from the panel side (or cross-fades it under reduced motion) as it appears. */
export function enter(element: HTMLElement, from: RegionSide): void {
  const style = getComputedStyle(document.documentElement);
  const slide = tokenMilliseconds(style.getPropertyValue("--dur-panel"));
  const easing = style.getPropertyValue("--ease-enter").trim() || "linear";
  if (slide > 0) {
    element.animate(
      [
        { transform: from === "left" ? "translateX(-24px)" : "translateX(24px)", opacity: 0 },
        { transform: "translateX(0)", opacity: 1 },
      ],
      { duration: slide, easing },
    );
  } else {
    element.animate([{ opacity: 0 }, { opacity: 1 }], {
      duration: tokenMilliseconds(style.getPropertyValue("--dur-fade")),
    });
  }
}
