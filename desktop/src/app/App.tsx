import { useEffect, useState } from "react";

import type { CatalogSelection } from "../features/projects/treeModel";
import { ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { useAppearance } from "../theme/useAppearance";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { Toolbar } from "./Toolbar";
import { WorkbenchDataProvider } from "./workbenchData";

/** Main window shell: toolbar, project sidebar and reader area (T2.7 skeleton). */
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

  return (
    <WorkbenchDataProvider>
      <div className="shell" data-sidebar={sidebarVisible ? "visible" : "hidden"}>
        <Toolbar
          appearance={appearance}
          onAppearanceChange={setAppearance}
          sidebarVisible={sidebarVisible}
          onToggleSidebar={() => {
            setSidebarVisible((visible) => !visible);
          }}
        />
        {/* Hidden rather than unmounted, so the tree keeps its expansion and search. */}
        <div className="sidebar-slot" hidden={!sidebarVisible}>
          <ProjectSidebar
            selection={selection}
            onSelectionChange={setSelection}
            onSelectedEntryChange={setSelectedEntry}
          />
        </div>
        <ReaderPlaceholder host={host} selected={selection === null ? null : selectedEntry} />
      </div>
    </WorkbenchDataProvider>
  );
}
