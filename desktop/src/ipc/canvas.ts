import type { CanvasDocument, DesignPictureClip, ScreenPictureKey, ShownCanvasPicture } from "../generated/bindings";
import { call } from "./host";

/**
 * `open_canvas`: the canvas `relativePath` of a specification with its nodes in drawing order, its
 * steps and its start screen; each screen's file is resolved to a design of the specification and
 * its revision (register a `Live` view with it), or reported as not found, not a design or
 * unreadable. A canvas that does not parse comes back as `Invalid` with its problem and position;
 * the reader then shows its source and disables Design with that reason. Reads only.
 */
export function openCanvas(specificationId: string, relativePath: string): Promise<CanvasDocument> {
  return call("open_canvas", { specification_id: specificationId, relative_path: relativePath });
}

/**
 * `canvas_pictures`: the kept picture of each screen of `screens`, in order, or `null` for one that
 * has none yet (SPEC-024 REQ-232.3). Show a picture by its `url` (the asset origin). Reads the
 * picture cache only.
 */
export function canvasPictures(screens: ScreenPictureKey[]): Promise<(ShownCanvasPicture | null)[]> {
  return call("canvas_pictures", { screens });
}

/**
 * `picture_screen`: the host captures `screen` from this window where `clip` says its live frame is
 * drawn and keeps the picture in the cache. Call it only for a frame that has rendered and lies
 * wholly in view with nothing over it (the canvas hides its labels and steps meanwhile). Writes the
 * picture cache only.
 */
export function pictureScreen(screen: ScreenPictureKey, clip: DesignPictureClip): Promise<ShownCanvasPicture> {
  return call("picture_screen", { screen, clip });
}
