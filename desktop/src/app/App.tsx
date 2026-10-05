import { useCallback, useEffect, useState } from "react";

import { SplitView } from "../components";
import { ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { currentPlatform } from "../theme/platform";
import { useAppearance } from "../theme/useAppearance";
import { SidebarTitleBar, WindowToolbar } from "./WindowToolbar";
import { windowChromeFor } from "./windowChrome";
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
  const [appearance, setAppearance] = useAppearance();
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

  // Ctrl+Alt+S (Cmd+Option+S on macOS) shows or hides the sidebar, like View > Show sidebar.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const command = event.ctrlKey || event.metaKey;
      // AltGr reports Ctrl and Alt on Windows; it types characters and is not a shortcut.
      if (event.getModifierState("AltGraph") || !command || !event.altKey || event.shiftKey) {
        return;
      }
      if (event.code === "KeyS") {
        event.preventDefault();
        toggleSidebar();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [toggleSidebar]);

  const shownEntry = selection === null ? null : selectedEntry;

  return (
    <WorkbenchDataProvider>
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
                    appearance={appearance}
                    onAppearanceChange={setAppearance}
                  />
                  <ReaderPlaceholder host={host} selected={shownEntry} />
                </div>
              ),
            },
          ]}
        />
      </div>
    </WorkbenchDataProvider>
  );
}
