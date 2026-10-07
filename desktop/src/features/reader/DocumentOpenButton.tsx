import { useState } from "react";

import { Button, Icon, IconButton, InlineNotice, MenuButton, ModalDialog } from "../../components";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import { describeFailure } from "../../ipc/host";
import { openDocumentExternally } from "../../ipc/references";
import { currentPlatform, type Platform } from "../../theme/platform";

/** The file manager's name follows the operating system, as the native app's Finder action does. */
export function revealDocumentLabel(platform: Platform | undefined): string {
  return platform === "macos"
    ? "Reveal in Finder"
    : platform === "windows"
      ? "Reveal in Explorer"
      : "Reveal in file manager";
}

/** Explicit external actions on the shown file. Only the core decides whether opening is allowed. */
export function DocumentOpenButton({ selected }: { selected: SelectedEntry | null }) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const document = selected?.kind === "specification" ? selected.document : undefined;
  const specification = selected?.kind === "specification" ? selected.specification : null;
  const disabled = busy || document === undefined || specification === null || !specification.available;
  const perform = async (reveal: boolean) => {
    if (disabled) return;
    setBusy(true);
    try {
      await openDocumentExternally(specification.id, document.relative_path, reveal);
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setBusy(false);
    }
  };
  const dismiss = () => {
    setFailure(null);
  };
  return (
    <>
      <span className="toolbar-split-button">
        <IconButton
          variant="toolbar"
          label="Open in editor"
          icon={<Icon name="openExternally" />}
          disabled={disabled}
          onClick={() => {
            void perform(false);
          }}
        />
        <MenuButton
          variant="toolbar"
          size="regular"
          label="Document opening actions"
          icon={<Icon name="menu" size={10} />}
          disabled={disabled}
          open={menuOpen}
          onOpenChange={setMenuOpen}
          actions={[
            {
              label: revealDocumentLabel(currentPlatform),
              onSelect: () => {
                void perform(true);
              },
            },
          ]}
        />
      </span>
      {failure !== null && (
        <ModalDialog title="Couldn’t open the document externally" onCancel={dismiss}>
          <InlineNotice>{failure}</InlineNotice>
          <div className="dialog-actions">
            <Button onClick={dismiss}>Close</Button>
          </div>
        </ModalDialog>
      )}
    </>
  );
}
