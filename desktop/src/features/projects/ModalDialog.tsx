import { type ReactNode, useEffect, useId, useRef } from "react";

interface ModalDialogProps {
  title: string;
  /** Called for Escape and the Cancel action; ignored while `busy`, so work is not abandoned. */
  onCancel: () => void;
  busy?: boolean;
  children: ReactNode;
  className?: string;
}

/**
 * A modal sheet on the native `<dialog>` element, which traps focus and restores it on close.
 * Local to the projects feature until the shared components (T2.6) provide one.
 */
export function ModalDialog({ title, onCancel, busy, children, className }: ModalDialogProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog !== null && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      dialog?.close();
    };
  }, []);

  return (
    <dialog
      ref={dialogRef}
      className={["modal-dialog", className].filter(Boolean).join(" ")}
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
