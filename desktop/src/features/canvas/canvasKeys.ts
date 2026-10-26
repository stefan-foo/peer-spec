import type { KeyboardEvent } from "react";

import { inTextField } from "../../app/textFields";
import { currentPlatform } from "../../theme/platform";

/** Whether `event` is the platform's primary modifier with `key` (Ctrl on Windows and Linux, Cmd on macOS). */
function primaryKey(event: KeyboardEvent, key: string): boolean {
  const primary =
    currentPlatform === "macos" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return primary && !event.altKey && event.key.toLowerCase() === key;
}

/** What the canvas's stage keys act with, as it is at the key press. */
export interface StageKeyCommands {
  /** P: plays from the start screen. */
  play: () => void;
  /** V and R choose Select and Area; `null` where the person cannot comment. */
  toggleTool: ((tool: "select" | "area") => void) | null;
  /** Enter: opens the selected screen; `null` with no screen selected or one open. */
  openSelected: (() => void) | null;
  /** Delete and Backspace: removes what arranging selected; returns whether anything was. */
  removeSelection: () => boolean;
  /** Escape: ends the innermost thing; returns whether it ended one. */
  escape: () => boolean;
  /** The canvas view's own keys (moving and zooming); returns whether it took the key. */
  viewKey: (event: KeyboardEvent<HTMLDivElement>) => boolean;
}

/** A key pressed with the focus on the canvas's stage. */
export function onStageKey(event: KeyboardEvent<HTMLDivElement>, commands: StageKeyCommands): void {
  if (event.defaultPrevented || event.nativeEvent.isComposing) return;
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  const key = event.key.toLowerCase();
  if (plain && key === "p") {
    event.preventDefault();
    commands.play();
  } else if (plain && commands.toggleTool !== null && (key === "v" || key === "r")) {
    event.preventDefault();
    commands.toggleTool(key === "v" ? "select" : "area");
  } else if (plain && event.key === "Enter" && commands.openSelected !== null) {
    event.preventDefault();
    commands.openSelected();
  } else if (plain && (event.key === "Delete" || event.key === "Backspace")) {
    if (commands.removeSelection()) event.preventDefault();
  } else if (plain && event.key === "Escape") {
    if (commands.escape()) event.preventDefault();
  } else if (commands.viewKey(event)) {
    event.preventDefault();
  }
}

/**
 * Undo and Redo with the focus anywhere in the canvas but a text field (design §14, D50): the
 * primary modifier with Z, with Shift and Z, and (not on macOS) with Y.
 */
export function onUndoKey(
  event: KeyboardEvent<HTMLDivElement>,
  history: { available: boolean; undo: () => void; redo: () => void },
): void {
  if (
    event.defaultPrevented ||
    event.nativeEvent.isComposing ||
    !history.available ||
    inTextField(event.target)
  ) {
    return;
  }
  if (primaryKey(event, "z")) {
    event.preventDefault();
    if (event.shiftKey) history.redo();
    else history.undo();
  } else if (primaryKey(event, "y") && !event.shiftKey && currentPlatform !== "macos") {
    event.preventDefault();
    history.redo();
  }
}
