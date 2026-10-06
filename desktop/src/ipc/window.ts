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

/**
 * Takes this window's close requests (the close button, Alt+F4, the window menu): the window stays
 * open and `handler` runs instead. While a listener is registered Tauri keeps the window open; a
 * window without one closes as usual. Resolves to the function that stops listening; outside the
 * host it does nothing.
 */
export async function takeCloseRequests(handler: () => void): Promise<() => void> {
  if (!hasHost()) return () => undefined;
  return getCurrentWindow().onCloseRequested((event) => {
    event.preventDefault();
    handler();
  });
}

/** Whether the window is maximized; `false` outside the host. */
export async function isWindowMaximized(): Promise<boolean> {
  return hasHost() ? getCurrentWindow().isMaximized() : false;
}

/**
 * Sets the window's title. The host grants this, and closing, to the detached discussion windows,
 * which keep the system title bar and show their discussion's title in it
 * (`capabilities/window-discussion.json`).
 */
export async function setWindowTitle(title: string): Promise<void> {
  if (hasHost()) await getCurrentWindow().setTitle(title);
}
