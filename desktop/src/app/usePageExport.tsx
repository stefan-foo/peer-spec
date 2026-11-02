import { type ReactNode, useEffect, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../components";
import { describeFailure } from "../ipc/host";
import { pageExportUnavailable } from "../ipc/pages";

/** One way of exporting the shown page, for a menu entry. */
export interface PageExportAction {
  disabled: boolean;
  /** Why it is disabled, shown as the entry's tooltip. */
  unavailable: string | null;
  onSelect: () => void;
}

/** Export as PDF and Print of the shown page (SPEC-034 D9). */
export interface PageExport {
  pdf: PageExportAction;
  print: PageExportAction;
  /** The failure sheet while an export failed; render it once, anywhere in the tree. */
  failureDialog: ReactNode;
}

/**
 * Export as PDF and Print of one page, a design or a document: `pdf` and `print` run the host's
 * command, or are `null` while there is no page. Only one runs at a time. Unavailable with the
 * host's reason on a platform without a path; a failure is shown in a sheet titled `failureTitle`.
 */
export function usePageExport(
  pdf: (() => Promise<void>) | null,
  print: (() => Promise<void>) | null,
  failureTitle: string,
): PageExport {
  // `undefined` until the host answered: the entries stay disabled meanwhile, also where they cannot work.
  const [platformReason, setPlatformReason] = useState<string | null | undefined>(undefined);
  const [busy, setBusy] = useState<"pdf" | "print" | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    pageExportUnavailable().then(
      (reason) => {
        if (current) setPlatformReason(reason);
      },
      (error: unknown) => {
        if (current) setPlatformReason(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, []);
  const action = (kind: "pdf" | "print", run: (() => Promise<void>) | null): PageExportAction => {
    const reason =
      platformReason ??
      (busy === null ? null : busy === "pdf" ? "Exporting the PDF" : "Opening the print dialog");
    const disabled = run === null || platformReason === undefined || reason !== null;
    return {
      disabled,
      unavailable: reason,
      onSelect: () => {
        if (disabled || run === null) return;
        setBusy(kind);
        setFailure(null);
        run()
          .catch((error: unknown) => {
            setFailure(describeFailure(error));
          })
          .finally(() => {
            setBusy(null);
          });
      },
    };
  };
  const dismiss = () => {
    setFailure(null);
  };
  return {
    pdf: action("pdf", pdf),
    print: action("print", print),
    failureDialog:
      failure === null ? null : (
        <ModalDialog title={failureTitle} onCancel={dismiss} dismissOnOutsidePress>
          <InlineNotice>{failure}</InlineNotice>
          <div className="dialog-actions">
            <Button onClick={dismiss}>Close</Button>
          </div>
        </ModalDialog>
      ),
  };
}
