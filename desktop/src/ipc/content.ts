import { convertFileSrc } from "@tauri-apps/api/core";

import type { FrameMessage } from "../generated/bindings";
import { call } from "./host";

/**
 * The renderer document of the content frame, on the host's renderer protocol. The runtime decides
 * the URL form (`http://peerspec-renderer.localhost` on CEF, `peerspec-renderer://localhost` on
 * macOS WebKit), so it is not written here.
 */
export function rendererDocumentUrl(): string {
  return convertFileSrc("index.html", "peerspec-renderer");
}

/**
 * `check_frame_message`: the core's verdict on an envelope the content frame posted, for the
 * renderer generation the window shows. Call it only for messages whose source is the content
 * frame's window.
 */
export function checkFrameMessage(message: unknown, generation: string): Promise<FrameMessage> {
  return call("check_frame_message", { message, generation });
}
