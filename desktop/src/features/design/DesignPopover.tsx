import { type ReactNode, type RefObject, useEffect, useRef } from "react";

import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";

import "./design.css";

/**
 * A small native top-layer popover under `anchor` (the design bar's controls, a clicked link). It
 * closes on Escape, which it consumes so the Escape that closes it does not also leave design mode
 * (REQ-174.2), and on a press outside it. `anchor` is the control that opened it, which toggles it.
 */
export function DesignPopover({
  label,
  anchor,
  align = "end",
  onClose,
  children,
}: {
  /** Accessible name of the popover. */
  label: string;
  anchor: RefObject<HTMLElement | null>;
  align?: "start" | "center" | "end";
  onClose: () => void;
  children: ReactNode;
}) {
  const popover = useRef<HTMLDivElement>(null);
  useAnchoredOverlay(true, popover, anchor, align, 6);
  useDismissOnOutsidePress(true, popover, anchor, onClose);
  // Take the focus out of the design's frame, so Escape and Tab reach the app and close the popover
  // instead of leaving design mode; a field that took the focus itself keeps it.
  useEffect(() => {
    const element = popover.current;
    if (element !== null && !element.contains(document.activeElement)) {
      element.focus({ preventScroll: true });
    }
  }, []);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
      anchor.current?.focus();
    };
    // Capture: the reader's own Escape handling is on an ancestor and must not see this key.
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [onClose, anchor]);
  return (
    <div ref={popover} className="design-popover" popover="manual" role="dialog" aria-label={label} tabIndex={-1}>
      {children}
    </div>
  );
}
