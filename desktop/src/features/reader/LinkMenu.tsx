import { useRef } from "react";

import { type MenuAction, MenuPopup } from "../../components";

/**
 * The menu of a link in the content frame, opened where the person asked for it (a right click, or
 * the context-menu key or Shift+F10 on a focused link). The frame is an opaque page, so the menu is
 * the application's own pop-up under a point-sized anchor at the reported place. It takes the
 * keyboard focus when it opens; choosing an entry, Escape or a press elsewhere closes it, and
 * `onClose` returns the focus to the frame.
 */
export function LinkMenu({
  label,
  actions,
  left,
  top,
  onDismiss,
  onClose,
}: {
  /** Accessible name of the menu, for example "Link actions". */
  label: string;
  actions: readonly MenuAction[];
  /** Window coordinates of the place the menu opens at. */
  left: number;
  top: number;
  /** A press landed outside the menu or the window lost focus. */
  onDismiss: () => void;
  /** An entry was chosen, or Escape or Tab was pressed. */
  onClose: () => void;
}) {
  const anchorRef = useRef<HTMLSpanElement>(null);
  return (
    <>
      <span
        ref={anchorRef}
        className="reader-link-menu-anchor"
        style={{ left, top }}
        aria-hidden="true"
      />
      <MenuPopup
        label={label}
        actions={actions}
        anchor={anchorRef}
        align="start"
        onDismiss={onDismiss}
        onCloseAll={onClose}
      />
    </>
  );
}
