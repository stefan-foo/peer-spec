import type {
  DesignMessage,
  DesignView,
  DesignViewAccounting,
  DesignViewRequest,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `register_design_view`: registers a view of a design for this window's frames. Load `url` into an
 * iframe with `sandbox="allow-scripts"` when `scripts` is true and an empty `sandbox` otherwise
 * (an untrusted project runs no scripts). A reload, or a navigation the iframe's `load` event
 * revealed, registers a new view that names the one it replaces.
 */
export function registerDesignView(request: DesignViewRequest): Promise<DesignView> {
  return call("register_design_view", { request });
}

/** `end_design_view`: ends this window's view when its frame closes; ending it again does nothing. */
export function endDesignView(viewId: string): Promise<void> {
  return call("end_design_view", { view_id: viewId });
}

/**
 * `design_view_accounting`: what the view blocked (at most 50 listed entries, all counted) for the
 * design bar's blocked-requests control. Reads the view's in-memory lists only.
 */
export function designViewAccounting(viewId: string): Promise<DesignViewAccounting> {
  return call("design_view_accounting", { view_id: viewId });
}

/**
 * The tool a design frame holds (`setTool`): `none` lets the design take every click and key,
 * `select` reports `Hover`, `Pick` and `Clear`, `play` is for canvases, and `inert` is for while
 * this interface's overlay takes the pointer above the frame (Area, the text field over an element).
 */
export type DesignTool = "none" | "select" | "play" | "inert";

/**
 * What this interface posts into a design frame (`hostMessages` in `renderer/design/protocol.json`).
 * `setPlaces` takes at most 24 offsets, which the frame answers with `Boxes` by their index;
 * `measure` asks for `Ready` and `Boxes` now.
 */
export type DesignFrameCommand =
  | { name: "setTool"; payload: { tool: DesignTool } }
  | { name: "setPlaces"; payload: { offsets: number[] } }
  | { name: "measure"; payload: Record<string, never> }
  | { name: "revertPreviews"; payload: Record<string, never> };

/**
 * Posts `command` into the design frame `frame` (its `contentWindow`). The frame's origin is
 * opaque, so the target origin is `*`; the commands carry only view state and offsets.
 */
export function postToDesignFrame(frame: Window, command: DesignFrameCommand): void {
  frame.postMessage({ peerSpecProtocol: 1, kind: "message", ...command }, "*");
}

/**
 * `check_design_message`: the core's verdict on an envelope the frame of `viewId` posted. Call it
 * only for messages whose `event.source` is that frame's window; `toolActive` is this interface's
 * own tool state. Act only on the view state it returns.
 */
export function checkDesignMessage(
  viewId: string,
  message: unknown,
  toolActive: boolean,
): Promise<DesignMessage> {
  return call("check_design_message", { view_id: viewId, message, tool_active: toolActive });
}

/**
 * `open_design_in_browser`: opens the saved design `relativePath` of the specification in the
 * default web browser (the `.html` association when none is set). The core opens only a design of
 * that specification; outside the app the design runs without the frame's rules. Call it only on
 * the person's menu choice.
 */
export function openDesignInBrowser(specificationId: string, relativePath: string): Promise<void> {
  return call("open_design_in_browser", {
    specification_id: specificationId,
    relative_path: relativePath,
  });
}
