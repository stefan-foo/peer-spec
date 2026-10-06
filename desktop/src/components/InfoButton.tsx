import {
  type FocusEvent,
  type KeyboardEvent,
  type ReactElement,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import { useAnchoredOverlay, useDismissOnOutsidePress } from "./anchoredOverlay";
import { Icon } from "./icons/Icon";

import "./InfoButton.css";

const closeDelayMilliseconds = 150;
const popoverGap = 6;

/** Props of {@link InfoButton}. */
export interface InfoButtonProps {
  /** Names the topic for assistive technology, for example "About conflict handling". */
  title: string;
  /** The optional explanation, plain text. */
  details: string;
}

/**
 * A small info icon with a popover for optional explanation, so self-explanatory screens stay
 * concise. The popover opens on hover and on activation; hover alone closes again when the pointer
 * leaves, while a click or key press keeps it open until Escape, a click outside, or focus
 * leaving. The explanation is also the button's accessible description, so screen reader users
 * hear it without opening anything; the visible popover is therefore hidden from the accessibility
 * tree to avoid reading it twice.
 */
export function InfoButton({ title, details }: InfoButtonProps): ReactElement {
  const [open, setOpen] = useState(false);
  const pinned = useRef(false);
  const closeTimer = useRef<number | undefined>(undefined);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLSpanElement>(null);
  const popoverId = useId();
  const descriptionId = useId();

  const cancelClose = useCallback((): void => {
    window.clearTimeout(closeTimer.current);
    closeTimer.current = undefined;
  }, []);

  const close = useCallback((): void => {
    cancelClose();
    pinned.current = false;
    setOpen(false);
  }, [cancelClose]);

  useEffect(() => cancelClose, [cancelClose]);

  useDismissOnOutsidePress(open, popoverRef, buttonRef, close);
  useAnchoredOverlay(open, popoverRef, buttonRef, "center", popoverGap);

  // Scrolling moves the icon away; a popover kept inside the window would stay behind without it.
  useEffect(() => {
    if (!open) return;
    const dismiss = (event: Event): void => {
      if (event.target instanceof Node && popoverRef.current?.contains(event.target) === true) return;
      close();
    };
    // Capture, because scroll events of inner panes do not bubble.
    window.addEventListener("scroll", dismiss, true);
    return () => {
      window.removeEventListener("scroll", dismiss, true);
    };
  }, [open, close]);

  const handleKeyDown = (event: KeyboardEvent<HTMLSpanElement>): void => {
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      close();
    }
  };

  const handleBlur = (event: FocusEvent<HTMLSpanElement>): void => {
    if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
    close();
  };

  return (
    <span
      className="ps-info"
      onPointerEnter={() => {
        cancelClose();
        setOpen(true);
      }}
      onPointerLeave={() => {
        if (pinned.current) return;
        cancelClose();
        closeTimer.current = window.setTimeout(close, closeDelayMilliseconds);
      }}
      onKeyDown={handleKeyDown}
      onBlur={handleBlur}
    >
      <button
        ref={buttonRef}
        type="button"
        className="ps-info-button"
        aria-label={title}
        aria-describedby={descriptionId}
        aria-expanded={open}
        aria-controls={open ? popoverId : undefined}
        onClick={() => {
          if (open && pinned.current) {
            close();
          } else {
            cancelClose();
            pinned.current = true;
            setOpen(true);
          }
        }}
      >
        <Icon name="information" size={16} />
      </button>
      <span id={descriptionId} className="ps-info-description">
        {details}
      </span>
      {open
        ? // A portal, because an ancestor with a transform (the inline discussion card) becomes the
          // containing block of `position: fixed` and would shift the window coordinates. React still
          // delivers the popover's pointer events to this element, so hovering it keeps it open.
          createPortal(
            <span ref={popoverRef} id={popoverId} className="ps-info-popover" aria-hidden="true">
              {details}
            </span>,
            document.body,
          )
        : null}
    </span>
  );
}
