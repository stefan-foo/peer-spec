import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, LoadingStatus, ModalDialog } from "../../components";
import type { InstalledPlugin, PluginPackagePreview } from "../../generated/bindings";
import { describeFailure, hasHost } from "../../ipc/host";
import { choosePluginPackage, inspectPluginPackage, listPlugins, uninstallPlugin } from "../../ipc/plugins";
import { ExtensionRow } from "./ExtensionRow";
import { InstallExtensionDialog } from "./InstallExtensionDialog";
import { SettingsPage } from "./SettingsPage";
import { SettingsSection } from "./SettingsSection";

/** What the Settings search matches the Extensions section by, besides its title. */
export const extensionsSearchTerms: readonly string[] = [
  "Install from file",
  "Install",
  "Uninstall",
  "Viewer",
];

/** An extension package the person chose and the core inspected, waiting for Install. */
interface ChosenPackage {
  path: string;
  preview: PluginPackagePreview;
}

/**
 * The Extensions page (SPEC-022 D9): the installed extensions as plain rows with a switch and a
 * "…" menu, and Install from file… at the head. Choosing a package reads it without installing and
 * asks for confirmation; Uninstall… asks too. The list is read again when any window, this one
 * included, changes the extensions (the change notice of every save).
 */
export function ExtensionsSettings(): ReactElement {
  const [plugins, setPlugins] = useState<InstalledPlugin[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [chosen, setChosen] = useState<ChosenPackage | null>(null);
  const [uninstalling, setUninstalling] = useState<InstalledPlugin | null>(null);
  const [uninstallBusy, setUninstallBusy] = useState(false);
  const [uninstallFailure, setUninstallFailure] = useState<string | null>(null);
  // Any window installing, removing or switching an extension.
  const settingsRevision = useSettingsRevision("Plugins");

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    listPlugins().then(
      (installed) => {
        if (!current) return;
        setFailure(null);
        setPlugins(installed);
      },
      (error: unknown) => {
        if (current) setFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [settingsRevision]);

  const choose = async (): Promise<void> => {
    setFailure(null);
    setChoosing(true);
    try {
      const path = await choosePluginPackage("Install extension");
      if (path !== null) setChosen({ path, preview: await inspectPluginPackage(path) });
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setChoosing(false);
    }
  };

  const closeUninstall = (): void => {
    setUninstalling(null);
    setUninstallFailure(null);
  };

  const uninstall = async (plugin: InstalledPlugin): Promise<void> => {
    setUninstallFailure(null);
    setUninstallBusy(true);
    try {
      await uninstallPlugin(plugin.id);
      setUninstalling(null);
    } catch (error: unknown) {
      setUninstallFailure(describeFailure(error));
    } finally {
      setUninstallBusy(false);
    }
  };

  return (
    <SettingsPage title="Extensions">
      <SettingsSection
        title="Installed extensions"
        actions={
          <Button
            aria-disabled={choosing}
            onClick={() => {
              if (!choosing) void choose();
            }}
          >
            Install from file…
          </Button>
        }
      >
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        {plugins === null ? (
          failure === null && hasHost() && <LoadingStatus bar>Loading extensions…</LoadingStatus>
        ) : plugins.length === 0 ? (
          <p className="settings-secondary extension-empty" role="status">
            No extensions installed
          </p>
        ) : (
          plugins.map((plugin) => (
            <ExtensionRow key={plugin.id} plugin={plugin} onUninstall={setUninstalling} />
          ))
        )}
      </SettingsSection>
      {chosen !== null && (
        <InstallExtensionDialog
          path={chosen.path}
          preview={chosen.preview}
          onCancel={() => {
            setChosen(null);
          }}
          onInstalled={() => {
            setChosen(null);
          }}
        />
      )}
      {uninstalling !== null && (
        <ModalDialog
          title={`Uninstall ${uninstalling.name}?`}
          onCancel={closeUninstall}
          busy={uninstallBusy}
          dismissOnOutsidePress
        >
          <div className="dialog-form">
            <p className="dialog-note">
              Preferences will be removed. Any private document data will be kept separately on this device
              and will not be restored automatically if you reinstall the extension.
            </p>
            {uninstallFailure !== null && (
              <InlineNotice title="The extension was not uninstalled">{uninstallFailure}</InlineNotice>
            )}
            <div className="dialog-actions">
              <Button onClick={closeUninstall} disabled={uninstallBusy}>
                Cancel
              </Button>
              <Button
                variant="destructive"
                disabled={uninstallBusy}
                onClick={() => {
                  void uninstall(uninstalling);
                }}
              >
                Uninstall
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </SettingsPage>
  );
}
