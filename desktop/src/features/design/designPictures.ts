import type { DesignPictureClip } from "../../generated/bindings";

/**
 * Taking the pictures of a design request (SPEC-024 REQ-183, design §11): the host captures each
 * screen from the window when the request is sent, with the numbered places the overlay draws
 * above the frame. The interface only says where the screen is; while the host captures, the
 * stage hides the controls that float over the design (the selection dialog, the tray, the text
 * field), so the picture shows the design and its places.
 */

/** Sends a design request with the clips of its screens while the floating controls are hidden. */
export type PictureSending = <T>(send: (clips: DesignPictureClip[]) => Promise<T>) => Promise<T>;

/** The attribute on `.design-stage` that hides its floating controls (`design.css`). */
const capturingAttribute = "data-capturing";

/**
 * The visible part of the frame box `box` (the frame with its overlay) of `screenPath`, drawn at
 * `frameScale`, within the stage `stage` less the `covered` pixels a panel floats over at its right,
 * and within the window, in CSS pixels. A screen that is not visible has an empty clip, which the
 * host reports as its missing picture's reason.
 */
export function pictureClip(
  screenPath: string,
  box: DOMRect,
  stage: DOMRect,
  covered: number,
  frameScale: number,
): DesignPictureClip {
  const left = Math.max(box.left, stage.left, 0);
  const top = Math.max(box.top, stage.top, 0);
  const right = Math.min(box.right, stage.right - covered, window.innerWidth);
  const bottom = Math.min(box.bottom, stage.bottom, window.innerHeight);
  return {
    screen_path: screenPath,
    x: left,
    y: top,
    width: Math.max(0, right - left),
    height: Math.max(0, bottom - top),
    frame_scale: frameScale,
  };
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
