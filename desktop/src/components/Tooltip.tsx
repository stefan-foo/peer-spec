import { type ReactElement, type RefObject, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { useAnchoredOverlay } from "./anchoredOverlay";

import "./Tooltip.css";

/** How long the pointer rests on an element before its tooltip appears. Keyboard focus shows it at once. */
export const tooltipHoverDelayMilliseconds = 500;

const tooltipGap = 6;

/** What a tooltip says: the name of the control and, when it has one, its shortcut in the platform's spelling. */
export interface TooltipContent {
  label: string;
  shortcut?: string | undefined;
  /** Optional presentation for passive descriptions that contain several fields. */
  bubbleClassName?: string | undefined;
}

/** The tooltip of one element, from {@link useTooltip}. */
export interface TooltipBinding {
  /** Goes on the element as `aria-describedby`; set only while the tooltip is shown. */
  describedBy: string | undefined;
  /** Render this beside the element; it is empty while the tooltip is hidden. */
  bubble: ReactElement | null;
}

/**
 * The tooltip of an icon-only or otherwise unlabeled control, replacing the native `title`:
 * it appears after the pointer rests on the element for 500 ms and at once on keyboard focus
 * (`:focus-visible`, so a click that focuses the element shows nothing), and it goes away on
 * Escape, blur, pressing the element and when the pointer leaves. Touch hover never opens it.
 * Escape that dismisses a tooltip is consumed while the element has the focus or the pointer, so it
 * does not also close a dialog around it.
 *
 * The listeners are native and sit on `anchor`, so they do not collide with the element's own
 * React handlers or refs. The bubble is portaled to the document body and placed by
 * {@link useAnchoredOverlay}, below the element or above it when there is no room; it never takes
 * the pointer. A disabled element still gets its tooltip where the engine delivers pointer events
 * for disabled controls. Pass `undefined` for no tooltip.
 */
export function useTooltip(
  anchor: RefObject<HTMLElement | null>,
  content: TooltipContent | undefined,
): TooltipBinding {
  const [open, setOpen] = useState(false);
  // Whether the pointer is over the element, so Escape can tell a tooltip it explains from one left behind.
  const hovered = useRef(false);
  const bubbleRef = useRef<HTMLSpanElement>(null);
  const bubbleId = useId();
  const enabled = content !== undefined;

  useEffect(() => {
    const element = anchor.current;
    if (!enabled || element === null) return;
    let timer: number | undefined;
    const cancelTimer = (): void => {
      window.clearTimeout(timer);
      timer = undefined;
    };
    const hide = (): void => {
      cancelTimer();
      setOpen(false);
    };
    const onPointerLeave = (): void => {
      hovered.current = false;
      hide();
    };
    const onPointerEnter = (event: PointerEvent): void => {
      if (event.pointerType === "touch") return;
      hovered.current = true;
      cancelTimer();
      timer = window.setTimeout(() => {
        setOpen(true);
      }, tooltipHoverDelayMilliseconds);
    };
    const onFocus = (): void => {
      if (element.matches(":focus-visible")) {
        cancelTimer();
        setOpen(true);
      }
    };
    element.addEventListener("pointerenter", onPointerEnter);
    element.addEventListener("pointerleave", onPointerLeave);
    element.addEventListener("pointerdown", hide);
    element.addEventListener("focus", onFocus);
    element.addEventListener("blur", hide);
    return () => {
      element.removeEventListener("pointerenter", onPointerEnter);
      element.removeEventListener("pointerleave", onPointerLeave);
      element.removeEventListener("pointerdown", hide);
      element.removeEventListener("focus", onFocus);
      element.removeEventListener("blur", hide);
      hide();
    };
  }, [anchor, enabled]);

  const shown = open && content !== undefined;

  useEffect(() => {
    if (!shown) return;
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      setOpen(false);
      // A tooltip whose element neither has the focus nor the pointer was left behind, for example
      // when the element opened a menu that took the focus; that Escape belongs to the menu.
      if (document.activeElement !== anchor.current && !hovered.current) return;
      event.stopPropagation();
      event.preventDefault();
    };
    // Capture, so the Escape is consumed before a dialog or pane handles it.
    window.addEventListener("keydown", onKeyDown, true);
    // Scrolling moves the element away from a tooltip that was placed for its old position.
    const dismiss = (): void => {
      setOpen(false);
    };
    window.addEventListener("scroll", dismiss, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("scroll", dismiss, true);
    };
  }, [anchor, shown]);

  useAnchoredOverlay(shown, bubbleRef, anchor, "center", tooltipGap);

  const bubble = shown
    ? createPortal(
        <span
          ref={bubbleRef}
          id={bubbleId}
          role="tooltip"
          className={["ps-tooltip", content.bubbleClassName].filter(Boolean).join(" ")}
        >
          {content.label.includes("\n")
            ? content.label.split("\n").map((line, index) => (
                <span key={index} className="ps-tooltip-line">
                  {line}
                  {"\n"}
                </span>
              ))
            : content.label}
          {content.shortcut === undefined ? null : (
            <span className="ps-tooltip-shortcut">{content.shortcut}</span>
          )}
        </span>,
        document.body,
      )
    : null;
  return { describedBy: shown ? bubbleId : undefined, bubble };
}

/** Props of {@link Tooltip}. */
export interface TooltipProps<Anchor extends HTMLElement = HTMLButtonElement> extends TooltipContent {
  /** Renders the element; attach `ref` and `describedBy` (as `aria-describedby`) to it. */
  children: (anchor: { ref: RefObject<Anchor | null>; describedBy: string | undefined }) => ReactElement;
}

/** {@link useTooltip} for an element that is not an {@link IconButton}, for example a window control. */
export function Tooltip<Anchor extends HTMLElement = HTMLButtonElement>({
  label,
  shortcut,
  bubbleClassName,
  children,
}: TooltipProps<Anchor>): ReactElement {
  const anchor = useRef<Anchor | null>(null);
  const { describedBy, bubble } = useTooltip(anchor, { label, shortcut, bubbleClassName });
  return (
    <>
      {children({ ref: anchor, describedBy })}
      {bubble}
    </>
  );
}
