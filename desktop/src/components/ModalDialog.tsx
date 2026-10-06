import { type ReactNode, type RefObject, useEffect, useId, useRef } from "react";

import { useFocusAfterBusy } from "./useFocusAfterBusy";

import "./ModalDialog.css";

interface ModalDialogProps {
  title: string;
  /** Called for Escape and the Cancel action; ignored while `busy`, so work is not abandoned. */
  onCancel: () => void;
  busy?: boolean;
  children: ReactNode;
  className?: string;
}

/**
 * Opens `dialogRef` as a modal on mount and closes it on unmount. The native `<dialog>` traps focus
 * and restores it on close. For dialogs whose layout does not fit {@link ModalDialog}.
 */
export function useModalDialog(dialogRef: RefObject<HTMLDialogElement | null>): void {
  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog !== null && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      dialog?.close();
    };
  }, [dialogRef]);
}

/** A titled modal sheet on the native `<dialog>` element (padding 20, title2). */
export function ModalDialog({ title, onCancel, busy, children, className }: ModalDialogProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);
  useModalDialog(dialogRef);
  useFocusAfterBusy(busy === true);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  return (
    <dialog
      ref={dialogRef}
      className={["modal-sheet", "modal-dialog", className].filter(Boolean).join(" ")}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        if (busy !== true) {
          onCancel();
        }
      }}
      onClose={(event) => {
        // Chromium closes a dialog on a second Escape even though the first was cancelled: while
        // work is running the sheet is shown again, otherwise the close is a cancel. Our own close
        // on unmount, or one that reopened, is not a request.
        const dialog = event.currentTarget;
        if (!mounted.current || dialog.open) return;
        if (busy === true) {
          dialog.showModal();
        } else {
          onCancel();
        }
      }}
    >
      <h2 id={titleId} className="modal-dialog-title">
        {title}
      </h2>
      {children}
    </dialog>
  );
}
