import {
  type FocusEvent,
  type ReactElement,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";

import { useAnchoredOverlay, useDismissOnOutsidePress } from "./anchoredOverlay";
import { Icon, type IconName } from "./icons/Icon";

import "./InfoButton.css";

const closeDelayMilliseconds = 150;
const popoverGap = 6;

/** Props of {@link InfoButton}. */
export interface InfoButtonProps {
  /** Names the topic for assistive technology, for example "About conflict handling". */
  title: string;
  /** The optional explanation, plain text. */
  details: string;
  /** A status icon when the explanation describes a warning rather than general help. */
  icon?: IconName;
  /** Explicit actions related to the explanation, revealed with the popover. */
  action?: ReactNode;
  /** Lays out a longer popover, for example several fields on separate lines. */
  popoverClassName?: string;
}

/**
 * A small info icon with a popover for optional explanation, so self-explanatory screens stay
 * concise. The popover opens on hover and on activation; hover alone closes again when the pointer
 * leaves, while a click or key press keeps it open until Escape, a click outside, or focus
 * leaving. The explanation is also the button's accessible description, so screen reader users
 * hear it without opening anything. The visible explanation is hidden from the accessibility tree
 * to avoid reading it twice; any related actions remain accessible.
 */
export function InfoButton({
  title,
  details,
  icon = "information",
  action,
  popoverClassName,
}: InfoButtonProps): ReactElement {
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

  // Scrolling moves the icon away. Capture Escape too: WebKit mouse activation can leave
  // focus outside the button, and dismissing help must not dismiss the surrounding settings/dialog.
  useEffect(() => {
    if (!open) return;
    const dismiss = (event: Event): void => {
      if (event.target instanceof Node && popoverRef.current?.contains(event.target) === true) return;
      close();
    };
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") return;
      // A related action's menu owns Escape until it closes back to its trigger.
      if (
        event.target instanceof Element &&
        popoverRef.current?.contains(event.target) === true &&
        event.target.closest("[role='menu']") !== null
      ) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      close();
      buttonRef.current?.focus();
    };
    // Capture, because scroll events of inner panes do not bubble.
    window.addEventListener("scroll", dismiss, true);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open, close]);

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
        <Icon name={icon} size={16} />
      </button>
      <span id={descriptionId} className="ps-info-description">
        {details}
      </span>
      {open && (
        // Keep the dialog ancestry so its modal interaction boundary includes the explanation.
        // The top layer escapes ancestor clipping and transforms without a document-body portal.
        <span
          ref={popoverRef}
          id={popoverId}
          className={["ps-info-popover", popoverClassName].filter(Boolean).join(" ")}
          popover="manual"
          aria-hidden={action === undefined ? true : undefined}
        >
          <span aria-hidden="true">{details}</span>
          {action !== undefined && <span className="ps-info-actions">{action}</span>}
        </span>
      )}
    </span>
  );
}
