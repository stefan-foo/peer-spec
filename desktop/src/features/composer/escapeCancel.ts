import type { KeyboardEvent } from "react";

/**
 * Whether `event` is an Escape that closes the floating composer or card around the focused element:
 * nothing inside (a popup, the composer's own Escape handling) used it, and it is not meant for a
 * dialog the element sits in.
 */
export function cancelsOnEscape(event: KeyboardEvent<HTMLElement>): boolean {
  const inDialog = event.target instanceof Element && event.target.closest("dialog") !== null;
  return event.key === "Escape" && !event.defaultPrevented && !inDialog;
}
