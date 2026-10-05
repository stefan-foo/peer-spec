import { useEffect, useState } from "react";

import { ProjectSidebar } from "../features/projects/ProjectSidebar";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { useAppearance } from "../theme/useAppearance";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { Toolbar } from "./Toolbar";

/** Main window shell: toolbar, project sidebar and reader area (T2.7 skeleton). */
export function App() {
  const [appearance, setAppearance] = useAppearance();
  const [sidebarVisible, setSidebarVisible] = useState(true);
  const [host, setHost] = useState<HostState>({ kind: "loading" });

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
    <div className="shell" data-sidebar={sidebarVisible ? "visible" : "hidden"}>
      <Toolbar
        appearance={appearance}
        onAppearanceChange={setAppearance}
        sidebarVisible={sidebarVisible}
        onToggleSidebar={() => {
          setSidebarVisible((visible) => !visible);
        }}
      />
      {sidebarVisible && <ProjectSidebar />}
      <ReaderPlaceholder host={host} />
    </div>
  );
}
