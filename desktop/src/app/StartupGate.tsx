import { type ReactNode, useCallback, useEffect, useState } from "react";

import { InlineNotice, LoadingStatus } from "../components";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { type AppearanceModel, useAppearance } from "../theme/useAppearance";
import { StoreRefusalScreen } from "./StoreRefusalScreen";

import "./startup.css";

/**
 * Decides what the window shows before the application: while the host answers, a blank window
 * (with a delayed "Loading…" when it takes long); when the core refused to open the workbench, the
 * refusal screen (T2.7); otherwise the application. A successful retry or Start fresh loads the
 * application in place, so nothing is lost by a restart. After a Start fresh a dismissible notice
 * names the archive. The saved appearance is read here and applied before the first screen is
 * drawn, so a dark or light choice does not flash the system appearance first; the application
 * receives it for Settings.
 */
export function StartupGate({ children }: { children: (appearance: AppearanceModel) => ReactNode }) {
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  // The saved preferences live in the store, so they are read once the store is open.
  const appearance = useAppearance(host.kind !== "loading" && host.kind !== "failed");
  const [archivedDirectory, setArchivedDirectory] = useState<string | null>(null);

  const load = useCallback(() => {
    void loadHostState().then(setHost);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  let content: ReactNode;
  if (host.kind === "loading" || (host.kind !== "failed" && !appearance.loaded)) {
    content = (
      <div className="startup-loading">
        <LoadingStatus />
      </div>
    );
  } else if (host.kind === "failed") {
    content = (
      <StoreRefusalScreen
        failure={host.failure}
        onOpened={(archived) => {
          setArchivedDirectory(archived);
          load();
        }}
      />
    );
  } else {
    content = children(appearance);
  }

  return (
    <div className="startup-gate">
      <div className="startup-gate-content">{content}</div>
      {archivedDirectory !== null && host.kind !== "failed" && (
        <div className="startup-gate-notice">
          <InlineNotice
            severity="information"
            title="Earlier data was archived"
            onDismiss={() => {
              setArchivedDirectory(null);
            }}
          >
            {archivedDirectory}. Nothing was deleted; a new data folder is in use.
          </InlineNotice>
        </div>
      )}
    </div>
  );
}
