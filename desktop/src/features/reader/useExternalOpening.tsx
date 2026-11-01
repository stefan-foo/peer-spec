import { type ReactNode, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { DocumentDestination, DocumentEntry, SpecificationRow } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { openDocumentExternally } from "../../ipc/references";
import type { SelectedEntry } from "../projects/ProjectSidebar";

/** External actions on one document, for the View menu and for a file the reader cannot preview. */
export interface ExternalOpening {
  /** Whether the document can be opened now: its folder is available and no action is running. */
  canOpen: boolean;
  /**
   * Opens the document with the saved editor (else its system association), or, with `reveal`,
   * shows it in the file manager.
   */
  open: (reveal: boolean) => void;
  /** Opens the document with its system association, whatever editor is saved. */
  openInNativeApp: () => void;
  /** The failure sheet while the core refused an action; render it once, anywhere in the tree. */
  failureDialog: ReactNode;
}

/**
 * Explicit external actions on the shown file. Only the core decides whether opening is allowed:
 * this sends the inventory locator and the chosen action, and shows what the core refused.
 */
export function useExternalOpening(selected: SelectedEntry | null): ExternalOpening {
  const document = selected?.kind === "specification" ? selected.document : undefined;
  const specification = selected?.kind === "specification" ? selected.specification : null;
  return useDocumentOpening(specification, document);
}

/** The same actions on a given document of a specification; none is possible without both. */
export function useDocumentOpening(
  specification: SpecificationRow | null,
  document: DocumentEntry | undefined,
): ExternalOpening {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const canOpen = !busy && document !== undefined && specification !== null && specification.available;
  const run = (destination: DocumentDestination) => {
    if (!canOpen) return;
    setBusy(true);
    openDocumentExternally(specification.id, document.relative_path, destination)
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
    open: (reveal) => {
      run(reveal ? "reveal" : "preferred_editor");
    },
    openInNativeApp: () => {
      run("system_default");
    },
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
