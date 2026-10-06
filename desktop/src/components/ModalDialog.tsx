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
    >
      <h2 id={titleId} className="modal-dialog-title">
        {title}
      </h2>
      {children}
    </dialog>
  );
}
