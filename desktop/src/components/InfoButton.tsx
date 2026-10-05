import {
  type FocusEvent,
  type KeyboardEvent,
  type ReactElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { Icon } from "./icons/Icon";

import "./InfoButton.css";

const closeDelayMilliseconds = 150;
const viewportMargin = 8;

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
  const wrapperRef = useRef<HTMLSpanElement>(null);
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

  // Close on a pointer press outside the button and popover.
  useEffect(() => {
    if (!open) return;
    const handler = (event: PointerEvent): void => {
      if (event.target instanceof Node && wrapperRef.current?.contains(event.target) === true) return;
      close();
    };
    document.addEventListener("pointerdown", handler);
    return () => {
      document.removeEventListener("pointerdown", handler);
    };
  }, [open, close]);

  // Keep the popover inside the window: flip above when there is no room below, and slide
  // horizontally.
  useLayoutEffect(() => {
    const popover = popoverRef.current;
    if (!open || popover === null) return;
    popover.dataset["placement"] = "bottom";
    popover.style.removeProperty("--ps-popover-shift");
    const rect = popover.getBoundingClientRect();
    if (rect.bottom > window.innerHeight - viewportMargin) popover.dataset["placement"] = "top";
    if (rect.left < viewportMargin) {
      popover.style.setProperty("--ps-popover-shift", `${String(viewportMargin - rect.left)}px`);
    } else if (rect.right > window.innerWidth - viewportMargin) {
      popover.style.setProperty(
        "--ps-popover-shift",
        `${String(window.innerWidth - viewportMargin - rect.right)}px`,
      );
    }
  }, [open]);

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
      ref={wrapperRef}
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
      {open ? (
        <span ref={popoverRef} id={popoverId} className="ps-info-popover" aria-hidden="true">
          {details}
        </span>
      ) : null}
    </span>
  );
}
