import {
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  type SyntheticEvent,
  useEffect,
  useId,
  useRef,
} from "react";

import { useFocusAfterBusy } from "./useFocusAfterBusy";

import "./ModalDialog.css";

interface ModalDialogProps {
  title: string;
  /** Called for Escape and the Cancel action; ignored while `busy`, so work is not abandoned. */
  onCancel: () => void;
  busy?: boolean;
  /**
   * A press outside the sheet (on the dimmed window) cancels it, like Escape. Only for a dialog
   * whose cancel loses nothing: a notice, a list or a confirmation, not typed input or a running
   * operation.
   */
  dismissOnOutsidePress?: boolean;
  children: ReactNode;
  className?: string;
}

/** The `<dialog>` handlers that {@link useModalDialog} returns; spread them on the dialog. */
export interface ModalDialogHandlers {
  onCancel: (event: SyntheticEvent<HTMLDialogElement>) => void;
  onClose: (event: SyntheticEvent<HTMLDialogElement>) => void;
  onPointerDown: (event: PointerEvent<HTMLDialogElement>) => void;
  onClick: (event: MouseEvent<HTMLDialogElement>) => void;
}

/** Whether a pointer event is outside the dialog's box, which is where its backdrop receives it. */
function outsideDialog(event: MouseEvent<HTMLDialogElement>): boolean {
  if (event.target !== event.currentTarget) return false;
  const box = event.currentTarget.getBoundingClientRect();
  return (
    event.clientX < box.left ||
    event.clientX > box.right ||
    event.clientY < box.top ||
    event.clientY > box.bottom
  );
}

/**
 * Opens `dialogRef` as a modal on mount and closes it on unmount. The native `<dialog>` traps focus
 * and restores it on close. For dialogs whose layout does not fit {@link ModalDialog}.
 *
 * Returns the dialog's `onCancel` and `onClose` handlers, which turn Escape into a request:
 * `onCancel` is called for it unless `busy`, so work is not abandoned. Chromium closes a dialog on
 * a second Escape even though the first was cancelled; the sheet is then shown again, and the
 * close is a request like the first Escape. Our own close on unmount, or one that reopened, is
 * not a request.
 *
 * With `dismissOnOutsidePress` a press that starts and ends outside the dialog (on its backdrop) is
 * a request too, so text selected in the dialog and released outside does not dismiss it.
 */
export function useModalDialog(
  dialogRef: RefObject<HTMLDialogElement | null>,
  {
    onCancel,
    busy = false,
    dismissOnOutsidePress = false,
  }: { onCancel: () => void; busy?: boolean; dismissOnOutsidePress?: boolean },
): ModalDialogHandlers {
  const mounted = useRef(false);
  const pressedOutside = useRef(false);
  useEffect(() => {
    mounted.current = true;
    const dialog = dialogRef.current;
    if (dialog !== null && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      mounted.current = false;
      dialog?.close();
    };
  }, [dialogRef]);

  return {
    onCancel: (event) => {
      event.preventDefault();
      if (!busy) onCancel();
    },
    onClose: (event) => {
      const dialog = event.currentTarget;
      if (!mounted.current || dialog.open) return;
      dialog.showModal();
      if (!busy) onCancel();
    },
    onPointerDown: (event) => {
      pressedOutside.current = dismissOnOutsidePress && outsideDialog(event);
    },
    onClick: (event) => {
      const outside = pressedOutside.current && outsideDialog(event);
      pressedOutside.current = false;
      if (outside && !busy) onCancel();
    },
  };
}

/** A titled modal sheet on the native `<dialog>` element (padding 20, title2). */
export function ModalDialog({
  title,
  onCancel,
  busy,
  dismissOnOutsidePress,
  children,
  className,
}: ModalDialogProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const handlers = useModalDialog(dialogRef, {
    onCancel,
    busy: busy === true,
    dismissOnOutsidePress: dismissOnOutsidePress === true,
  });
  useFocusAfterBusy(busy === true);

  return (
    <dialog
      ref={dialogRef}
      className={["modal-sheet", "modal-dialog", className].filter(Boolean).join(" ")}
      aria-labelledby={titleId}
      {...handlers}
    >
      <h2 id={titleId} className="modal-dialog-title">
        {title}
      </h2>
      {children}
    </dialog>
  );
}
