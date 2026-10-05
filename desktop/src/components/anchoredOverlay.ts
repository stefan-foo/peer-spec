import { type RefObject, useEffect, useLayoutEffect } from "react";

/** Distance an overlay keeps from the window edges. */
const windowMargin = 8;

/** Which part of the anchor an overlay lines up with horizontally. */
export type OverlayAlign = "start" | "center" | "end";

/**
 * Places an open overlay (popover or menu) next to its anchor in window coordinates. Overlays are
 * `position: fixed`, so a dialog, scroll pane or split view that clips its overflow cannot cut them
 * off; this keeps them inside the window instead: below the anchor, or above it when there is no
 * room below, and slid horizontally to stay clear of the edges. It follows the anchor while the
 * window resizes or anything scrolls.
 */
export function useAnchoredOverlay(
  open: boolean,
  overlay: RefObject<HTMLElement | null>,
  anchor: RefObject<HTMLElement | null>,
  align: OverlayAlign,
  gap: number,
): void {
  useLayoutEffect(() => {
    if (!open) return;
    const place = (): void => {
      if (overlay.current === null || anchor.current === null) return;
      placeOverlay(overlay.current, anchor.current.getBoundingClientRect(), align, gap);
    };
    place();
    window.addEventListener("resize", place);
    // Capture, because scroll events of inner panes do not bubble.
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, overlay, anchor, align, gap]);
}

/**
 * Calls `onDismiss` when a pointer press lands outside both the overlay and its anchor while
 * `open`, so pressing the anchor toggles instead of closing and reopening.
 */
export function useDismissOnOutsidePress(
  open: boolean,
  overlay: RefObject<HTMLElement | null>,
  anchor: RefObject<HTMLElement | null>,
  onDismiss: () => void,
): void {
  useEffect(() => {
    if (!open) return;
    const handler = (event: PointerEvent): void => {
      const target = event.target;
      if (
        target instanceof Node &&
        (overlay.current?.contains(target) === true || anchor.current?.contains(target) === true)
      ) {
        return;
      }
      onDismiss();
    };
    document.addEventListener("pointerdown", handler);
    return () => {
      document.removeEventListener("pointerdown", handler);
    };
  }, [open, overlay, anchor, onDismiss]);
}

function placeOverlay(overlay: HTMLElement, anchor: DOMRect, align: OverlayAlign, gap: number): void {
  const { width, height } = overlay.getBoundingClientRect();
  const preferredLeft =
    align === "start"
      ? anchor.left
      : align === "end"
        ? anchor.right - width
        : anchor.left + anchor.width / 2 - width / 2;
  const left = Math.max(windowMargin, Math.min(preferredLeft, window.innerWidth - windowMargin - width));
  const below = anchor.bottom + gap;
  const above = anchor.top - gap - height;
  const fitsBelow = below + height <= window.innerHeight - windowMargin;
  const placement = fitsBelow || above < windowMargin ? "bottom" : "top";
  const top =
    placement === "bottom"
      ? Math.max(windowMargin, Math.min(below, window.innerHeight - windowMargin - height))
      : above;
  overlay.dataset["placement"] = placement;
  overlay.style.left = `${String(Math.round(left))}px`;
  overlay.style.top = `${String(Math.round(top))}px`;
}
