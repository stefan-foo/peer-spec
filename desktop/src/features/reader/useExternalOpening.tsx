import { type ReactNode, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import { describeFailure } from "../../ipc/host";
import { openDocumentExternally } from "../../ipc/references";
import type { SelectedEntry } from "../projects/ProjectSidebar";

/** External actions on the shown file, for the View menu. */
export interface ExternalOpening {
  /** Whether the shown file can be opened now: a file is shown, its folder is available, no action is running. */
  canOpen: boolean;
  /** Opens the shown file with its system association, or reveals it in the file manager. */
  open: (reveal: boolean) => void;
  /** The failure sheet while the core refused an action; render it once, anywhere in the tree. */
  failureDialog: ReactNode;
}

/**
 * Explicit external actions on the shown file. Only the core decides whether opening is allowed:
 * this sends the inventory locator and the chosen action, and shows what the core refused.
 */
export function useExternalOpening(selected: SelectedEntry | null): ExternalOpening {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const document = selected?.kind === "specification" ? selected.document : undefined;
  const specification = selected?.kind === "specification" ? selected.specification : null;
  const canOpen = !busy && document !== undefined && specification !== null && specification.available;
  const open = (reveal: boolean) => {
    if (!canOpen) return;
    setBusy(true);
    openDocumentExternally(specification.id, document.relative_path, reveal)
      .catch((error: unknown) => {
        setFailure(describeFailure(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  const dismiss = () => {
    setFailure(null);
  };
  return {
    canOpen,
    open,
    failureDialog:
      failure === null ? null : (
        <ModalDialog title="Couldn’t open the document externally" onCancel={dismiss} dismissOnOutsidePress>
          <InlineNotice>{failure}</InlineNotice>
          <div className="dialog-actions">
            <Button onClick={dismiss}>Close</Button>
          </div>
        </ModalDialog>
      ),
  };
}
