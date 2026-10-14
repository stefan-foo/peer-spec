import { type RefObject, useEffect, useLayoutEffect } from "react";

/** Distance an overlay keeps from the window edges. */
const windowMargin = 8;

/** Which part of the anchor an overlay lines up with horizontally. */
export type OverlayAlign = "start" | "center" | "end";

/** Where an overlay opens relative to its anchor: under it (a menu), or beside it (a submenu). */
export type OverlaySide = "below" | "beside";

/**
 * Places an open overlay (popover or menu) next to its anchor in window coordinates. Overlays are
 * `position: fixed`; native popovers enter the browser top layer before measurement, escaping
 * ancestor clipping and containment. Placement keeps them inside the window: below the anchor, or above it when there is no
 * room below, and slid horizontally to stay clear of the edges. It follows the anchor while the
 * window resizes or anything scrolls.
 *
 * With `side` "beside" the overlay opens at the anchor's trailing edge, or at its leading edge when
 * there is no room, with its top `inset` above the anchor's top (the padding of a menu, so the first
 * entries line up) and `align` ignored; `gap` is then the horizontal distance to the anchor.
 */
export function useAnchoredOverlay(
  open: boolean,
  overlay: RefObject<HTMLElement | null>,
  anchor: RefObject<HTMLElement | null>,
  align: OverlayAlign,
  gap: number,
  side: OverlaySide = "below",
  inset = 0,
): void {
  useLayoutEffect(() => {
    if (!open) return;
    // A closed native popover has no layout rectangle. Enter the top layer before measuring;
    // it also keeps window coordinates valid inside CSS containment and modal dialogs.
    if (overlay.current?.hasAttribute("popover") === true) overlay.current.showPopover();
    const place = (): void => {
      if (overlay.current === null || anchor.current === null) return;
      const anchorRect = anchor.current.getBoundingClientRect();
      if (side === "below") {
        placeOverlay(overlay.current, anchorRect, align, gap);
      } else {
        placeBeside(overlay.current, anchorRect, gap, inset);
      }
    };
    place();
    window.addEventListener("resize", place);
    // Capture, because scroll events of inner panes do not bubble.
    window.addEventListener("scroll", place, true);
    // An overlay whose content arrives after it opened (a card that loads its figures) is placed
    // again at its new size, so one that grew does not run past the window edge.
    const resized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
    if (overlay.current !== null) resized?.observe(overlay.current);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
      resized?.disconnect();
    };
  }, [open, overlay, anchor, align, gap, side, inset]);
}

/**
 * Calls `onDismiss` when a pointer press lands outside both the overlay and its anchor while
 * `open`, so pressing the anchor toggles instead of closing and reopening. A press in a document or
 * transcript frame never reaches this page, but it moves the focus out of the page, as does
 * switching to another application: losing the focus dismisses too.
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
    const blurred = (): void => {
      onDismiss();
    };
    document.addEventListener("pointerdown", handler);
    window.addEventListener("blur", blurred);
    return () => {
      document.removeEventListener("pointerdown", handler);
      window.removeEventListener("blur", blurred);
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

/** Where a `size` overlay goes beside `anchor` in a `viewport` window; see {@link useAnchoredOverlay}. */
export function besidePosition(
  anchor: { top: number; left: number; right: number },
  size: { width: number; height: number },
  viewport: { width: number; height: number },
  gap: number,
  inset: number,
): { left: number; top: number; placement: "right" | "left" } {
  const right = anchor.right + gap;
  const fitsRight = right + size.width <= viewport.width - windowMargin;
  const left = anchor.left - gap - size.width;
  const placement = fitsRight || left < windowMargin ? "right" : "left";
  const preferredLeft = placement === "right" ? right : left;
  return {
    placement,
    left: Math.max(windowMargin, Math.min(preferredLeft, viewport.width - windowMargin - size.width)),
    top: Math.max(windowMargin, Math.min(anchor.top - inset, viewport.height - windowMargin - size.height)),
  };
}

function placeBeside(overlay: HTMLElement, anchor: DOMRect, gap: number, inset: number): void {
  const { width, height } = overlay.getBoundingClientRect();
  const position = besidePosition(
    anchor,
    { width, height },
    { width: window.innerWidth, height: window.innerHeight },
    gap,
    inset,
  );
  overlay.dataset["placement"] = position.placement;
  overlay.style.left = `${String(Math.round(position.left))}px`;
  overlay.style.top = `${String(Math.round(position.top))}px`;
}
