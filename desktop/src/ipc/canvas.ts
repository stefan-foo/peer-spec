import type { CanvasDocument } from "../generated/bindings";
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
