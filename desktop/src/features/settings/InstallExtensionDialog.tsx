import { type ReactElement, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { PluginPackagePreview } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { installPlugin } from "../../ipc/plugins";

/** How many hex digits of the checksum the dialog shows; the full value is its tooltip. */
const shortChecksumLength = 12;

/** Props of {@link InstallExtensionDialog}. */
export interface InstallExtensionDialogProps {
  /** The package file the person chose. */
  path: string;
  /** What the core read from it, including the checksum the person confirms. */
  preview: PluginPackagePreview;
  onCancel: () => void;
  /** Called once the core installed it; the page reads the list again from its change notice. */
  onInstalled: () => void;
}

/**
 * Asks to install an extension package: who published it, the files it opens, whether it runs a
 * program on this computer and gives agents tools, that PeerSpec has not verified it and its
 * checksum. Install passes the checksum back, so the core refuses a file
 * that changed meanwhile. A refusal stays in the dialog with the core's message.
 */
export function InstallExtensionDialog({
  path,
  preview,
  onCancel,
  onInstalled,
}: InstallExtensionDialogProps): ReactElement {
  const [installing, setInstalling] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const install = async (): Promise<void> => {
    setFailure(null);
    setInstalling(true);
    try {
      await installPlugin(path, preview.checksum);
      onInstalled();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
      setInstalling(false);
    }
  };

  return (
    <ModalDialog title={`Install ${preview.name}?`} onCancel={onCancel} busy={installing}>
      <div className="dialog-form">
        <div className="extension-install-facts">
          <span>{`${preview.version} · ${preview.publisher}`}</span>
          {preview.installed_version !== null && (
            <span>{`Replaces version ${preview.installed_version}`}</span>
          )}
          {preview.viewers.length > 0 && <span>{`Opens ${preview.viewers.join(", ")} files`}</span>}
          {preview.private_state && (
            <span>
              Can read and save private document data on this device, including data saved by earlier
              versions.
            </span>
          )}
          {preview.import_actions?.map((action) => (
            <span key={action}>Adds a project action to import files with your confirmation ({action}).</span>
          ))}
          {preview.program && <span>Runs a program on this computer.</span>}
          {preview.agent_tools && <span>Gives agents tools.</span>}
          <span className="settings-secondary">
            Not verified by PeerSpec. Extensions run third-party code inside PeerSpec.
          </span>
          <span className="settings-secondary" title={preview.checksum}>
            {`Checksum ${preview.checksum.slice(0, shortChecksumLength)}`}
          </span>
        </div>
        {failure !== null && <InlineNotice title="The extension was not installed">{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button onClick={onCancel} disabled={installing}>
            Cancel
          </Button>
          <Button
            variant="prominent"
            disabled={installing}
            onClick={() => {
              void install();
            }}
          >
            Install
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
