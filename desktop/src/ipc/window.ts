import { getCurrentWindow } from "@tauri-apps/api/window";

import { hasHost } from "./host";

/**
 * The window commands of the title bar the interface draws on Windows (caption buttons). The host
 * grants exactly these to the main window (`capabilities/window-chrome-windows.json`); dragging
 * and double-click maximize come from Tauri's own `data-tauri-drag-region` handling. Outside the
 * host (a plain browser during development) every call does nothing.
 */

/** Minimizes the window. */
export async function minimizeWindow(): Promise<void> {
  if (hasHost()) await getCurrentWindow().minimize();
}

/** Maximizes the window, or restores it when it is maximized. */
export async function toggleMaximizeWindow(): Promise<void> {
  if (hasHost()) await getCurrentWindow().toggleMaximize();
}

/** Closes the window, as the system close button does. */
export async function closeWindow(): Promise<void> {
  if (hasHost()) await getCurrentWindow().close();
}

/** Whether the window is maximized; `false` outside the host. */
export async function isWindowMaximized(): Promise<boolean> {
  return hasHost() ? getCurrentWindow().isMaximized() : false;
}
