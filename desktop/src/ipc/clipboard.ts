import { currentPlatform } from "../theme/platform";
import { call, hasHost } from "./host";

/**
 * Writes plain text after an explicit Copy action. macOS uses the native host because WebKit
 * refuses asynchronous writes outside the original click; CEF and browser development use the
 * browser API. A native failure is reported to the caller, never retried through WebKit.
 */
export async function writeClipboardText(text: string): Promise<void> {
  if (hasHost() && currentPlatform === "macos") {
    await call<null>("write_clipboard_text", { text });
  } else {
    await navigator.clipboard.writeText(text);
  }
}
