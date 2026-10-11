import { type ReactNode, type RefObject, type SyntheticEvent, useEffect, useId, useRef } from "react";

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

/** The `<dialog>` handlers that {@link useModalDialog} returns; spread them on the dialog. */
export interface ModalDialogHandlers {
  onCancel: (event: SyntheticEvent<HTMLDialogElement>) => void;
  onClose: (event: SyntheticEvent<HTMLDialogElement>) => void;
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
 */
export function useModalDialog(
  dialogRef: RefObject<HTMLDialogElement | null>,
  { onCancel, busy = false }: { onCancel: () => void; busy?: boolean },
): ModalDialogHandlers {
  const mounted = useRef(false);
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
  };
}

/** A titled modal sheet on the native `<dialog>` element (padding 20, title2). */
export function ModalDialog({ title, onCancel, busy, children, className }: ModalDialogProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const handlers = useModalDialog(dialogRef, { onCancel, busy: busy === true });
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
