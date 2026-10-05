import { useCallback, useEffect, useMemo, useState } from "react";

import { Icon, SplitView } from "../components";
import { ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { ReaderControlsProvider, type ReaderDocument } from "../features/reader/ReaderControls";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { SettingsDialog } from "../features/settings/SettingsDialog";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { currentPlatform } from "../theme/platform";
import { useAppearance } from "../theme/useAppearance";
import { SidebarTitleBar, WindowToolbar } from "./WindowToolbar";
import { windowChromeFor } from "./windowChrome";
import { commandShortcutLabel, useAppCommand, useAppCommandSources } from "./appCommands";
import { WorkbenchDataProvider } from "./workbenchData";

const chrome = windowChromeFor(currentPlatform);

/**
 * The main window (T2.7): a full-height projects sidebar and the content column under one unified
 * title-bar toolbar, as in the native app. The sidebar column carries its own part of the title
 * bar (the sidebar toggle), so the divider runs through the whole window height; the content
 * column carries the location and the document controls. Hiding the sidebar keeps it mounted, so
 * the tree keeps its expansion, search and width.
 */
export function App() {
  const appearance = useAppearance();
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [sidebarVisible, setSidebarVisible] = useState(true);
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  const [selection, setSelection] = useState<CatalogSelection | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<SelectedEntry | null>(null);

  useEffect(() => {
    let current = true;
    void loadHostState().then((state) => {
      if (current) {
        setHost(state);
      }
    });
    return () => {
      current = false;
    };
  }, []);

  const toggleSidebar = useCallback(() => {
    setSidebarVisible((visible) => !visible);
  }, []);

  // The commands of the keymap (Ctrl+Alt+S shows or hides the sidebar, like View > Show or hide
  // sidebar) reach the controls that registered them from the keyboard and the host menu.
  useAppCommandSources();
  useAppCommand("toggle_sidebar", toggleSidebar);
  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);
  useAppCommand("open_settings", openSettings);

  const shownEntry = selection === null ? null : selectedEntry;
  // The document the reader shows, which the toolbar's presentation and zoom controls act on.
  const readerDocument = useMemo<ReaderDocument | null>(
    () =>
      shownEntry?.kind === "specification" && shownEntry.document !== undefined
        ? {
            key: { specificationId: shownEntry.specification.id, path: shownEntry.document.relative_path },
            kind: shownEntry.document.kind,
          }
        : null,
    [shownEntry],
  );
  // A link in the shown document selects the document it points to, like a click in the sidebar.
  const openDocument = useCallback((specificationId: string, path: string) => {
    setSelection({ kind: "document", specificationId, path });
  }, []);

  return (
    <WorkbenchDataProvider>
      <ReaderControlsProvider document={readerDocument}>
        <div className="shell" data-chrome={chrome}>
          <SplitView
            orientation="horizontal"
            panes={[
              {
                id: "sidebar",
                label: "Projects sidebar",
                defaultSize: 310,
                minSize: 250,
                maxSize: 440,
                collapsed: !sidebarVisible,
                content: (
                  <div className="shell-sidebar">
                    <SidebarTitleBar chrome={chrome} onToggleSidebar={toggleSidebar} />
                    <ProjectSidebar
                      selection={selection}
                      onSelectionChange={setSelection}
                      onSelectedEntryChange={setSelectedEntry}
                    />
                    {currentPlatform !== "macos" && (
                      <div className="sidebar-settings">
                        <button
                          type="button"
                          className="sidebar-settings-button"
                          title={`Settings (${commandShortcutLabel("open_settings")})`}
                          onClick={openSettings}
                        >
                          <Icon name="settings" size={14} />
                          <span>Settings</span>
                        </button>
                      </div>
                    )}
                  </div>
                ),
              },
              {
                id: "content",
                label: "Reader",
                minSize: 360,
                content: (
                  <div className="shell-content">
                    <WindowToolbar
                      chrome={chrome}
                      sidebarVisible={sidebarVisible}
                      onToggleSidebar={toggleSidebar}
                      selected={shownEntry}
                      onSelect={setSelection}
                    />
                    <ReaderPlaceholder host={host} selected={shownEntry} onOpenDocument={openDocument} />
                  </div>
                ),
              },
            ]}
          />
          {settingsOpen && (
            <SettingsDialog
              appearance={appearance}
              host={host}
              onClose={() => {
                setSettingsOpen(false);
              }}
            />
          )}
        </div>
      </ReaderControlsProvider>
    </WorkbenchDataProvider>
  );
}
