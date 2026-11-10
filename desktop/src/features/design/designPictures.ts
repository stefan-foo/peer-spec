import type { DesignPictureClip, DesignPlaceInput, DesignViewport } from "../../generated/bindings";
import { type DrawnBox, areaRegion, drawnBox, elementOffset, placePoint, pointAt, regionBox } from "./designSelection";

/**
 * Taking the pictures of a design request (SPEC-024 REQ-183, design §11): the host captures each
 * screen from the window when the request is sent, with the numbered places the overlay draws
 * above the frame. The interface only says where the screen is; while the host captures, the
 * stage hides the controls that float over the design (the selection dialog, the tray, the text
 * field), so the picture shows the design and its places.
 */

/**
 * Sends a design request with the clips of its screens while the floating controls are hidden.
 * `current` is the open selection the request sends after its kept places, or `null` when it sends
 * only the kept ones; each element, point or area among them also gets its close-up (SPEC-034 D8).
 */
export type PictureSending = <T>(
  current: DesignPlaceInput | null,
  send: (clips: DesignPictureClip[]) => Promise<T>,
) => Promise<T>;

/** Most pictures one request carries, its screens and close-ups together (REQ-183.1). */
export const maximumPictures = 8;

/** How far a point's close-up reaches around it, in the design's CSS pixels. */
const pointCloseUpRadius = 48;
/** The design shown around an area, or a pointed element's component, in its close-up, in the design's CSS pixels. */
const areaCloseUpMargin = 16;

/** The attribute on `.design-stage` that hides its floating controls (`design.css`). */
const capturingAttribute = "data-capturing";

/**
 * The visible part of the frame box `box` (the frame with its overlay) of `screenPath`, drawn at
 * `frameScale`, within the stage `stage` less the pixels a panel covers at either edge,
 * and within the window, in CSS pixels. A screen that is not visible has an empty clip, which the
 * host reports as its missing picture's reason.
 */
export function pictureClip(
  screenPath: string,
  box: DOMRect,
  stage: DOMRect,
  covered: { left: number; right: number },
  frameScale: number,
): DesignPictureClip {
  const left = Math.max(box.left, stage.left + covered.left, 0);
  const top = Math.max(box.top, stage.top, 0);
  const right = Math.min(box.right, stage.right - covered.right, window.innerWidth);
  const bottom = Math.min(box.bottom, stage.bottom, window.innerHeight);
  return {
    screen_path: screenPath,
    x: left,
    y: top,
    width: Math.max(0, right - left),
    height: Math.max(0, bottom - top),
    frame_scale: frameScale,
    place: null,
  };
}

/** `box` with the close-up's margin around it. */
function withMargin(box: DrawnBox | null): DrawnBox | null {
  const m = areaCloseUpMargin;
  return box === null ? null : { x: box.x - m, y: box.y - m, width: box.width + 2 * m, height: box.height + 2 * m };
}

/** Where a pointed element's close-up is: its component's box as reported, or its own, at the size it was pointed at. */
function elementCloseUp(
  input: Pick<DesignPlaceInput, "details">,
  viewport: Pick<DesignViewport, "width" | "height">,
): DrawnBox | null {
  const { details } = input;
  if (details.viewport.width !== viewport.width || details.viewport.height !== viewport.height) return null;
  // Places stored before components were reported have none.
  const component = details.component ?? null;
  return drawnBox(component === null ? details.bounds : component.bounds);
}

/**
 * The close-up of the element, point or area `input`, place `number` of the request (SPEC-034
 * D8): the part of the screen's clip `screen` around it (for an element, its whole component with
 * a margin), where the frame box `box` draws the design at `viewport` and `screen.frame_scale`.
 * `null` for a whole screen. A place that is not drawn at this size or not visible has an empty
 * clip, which the host reports as the close-up's missing picture's reason.
 */
export function closeUpClip(
  screen: DesignPictureClip,
  box: DOMRect,
  viewport: Pick<DesignViewport, "width" | "height">,
  input: Pick<DesignPlaceInput, "target" | "details">,
  number: number,
): DesignPictureClip | null {
  let around: DrawnBox | null;
  const point = placePoint(input);
  const region = areaRegion(input);
  if (elementOffset(input) !== null) {
    around = withMargin(elementCloseUp(input, viewport));
  } else if (point !== null) {
    const at = pointAt(point, viewport);
    const r = pointCloseUpRadius;
    around = at === null ? null : { x: at.x - r, y: at.y - r, width: 2 * r, height: 2 * r };
  } else if (region !== null) {
    around = withMargin(regionBox(region, viewport));
  } else {
    return null;
  }
  const empty = { ...screen, width: 0, height: 0, place: number };
  const { x, y, width, height, frame_scale: scale } = screen;
  if (around === null || x === null || y === null || width === null || height === null || scale === null) return empty;
  const left = Math.max(box.left + around.x * scale, x);
  const top = Math.max(box.top + around.y * scale, y);
  const right = Math.min(box.left + (around.x + around.width) * scale, x + width);
  const bottom = Math.min(box.top + (around.y + around.height) * scale, y + height);
  if (right <= left || bottom <= top) return empty;
  return { ...screen, x: left, y: top, width: right - left, height: bottom - top, place: number };
}

/**
 * Hides the floating controls of `stage`, waits until the window has drawn without them, runs
 * `send` and shows them again however it ends.
 */
export async function withControlsHidden<T>(stage: HTMLElement, send: () => Promise<T>): Promise<T> {
  stage.setAttribute(capturingAttribute, "");
  try {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return await send();
  } finally {
    stage.removeAttribute(capturingAttribute);
  }
}
