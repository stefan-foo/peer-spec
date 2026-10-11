import type { Platform } from "../theme/platform";

/**
 * Who draws the window's title bar. It mirrors the host's choice in
 * `crates/peer-spec-desktop/src/app_windows.rs`; change both together.
 *
 * - `custom` (Windows): no system title bar; the toolbar is the title bar, drags the window and
 *   ends with the caption buttons.
 * - `overlay` (macOS): a transparent title bar over the toolbar; the traffic lights are native
 *   and the toolbar leaves room for them and drags the window.
 * - `system` (Linux, unknown): the desktop environment's title bar above the toolbar.
 */
export type WindowChrome = "custom" | "overlay" | "system";

/** The title bar the host gives the main window on `platform`. */
export function windowChromeFor(platform: Platform | undefined): WindowChrome {
  switch (platform) {
    case "windows":
      return "custom";
    case "macos":
      return "overlay";
    default:
      return "system";
  }
}
