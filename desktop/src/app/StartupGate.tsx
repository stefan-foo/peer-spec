import { type ReactNode, useCallback, useEffect, useState } from "react";

import { InlineNotice } from "../components";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { StoreRefusalScreen } from "./StoreRefusalScreen";

import "./startup.css";

/**
 * Decides what the window shows before the application: while the host answers, nothing; when the
 * core refused to open the workbench, the refusal screen (T2.7); otherwise the application. A
 * successful retry or Start fresh loads the application in place, so nothing is lost by a restart.
 * After a Start fresh a dismissible notice names the archive.
 */
export function StartupGate({ children }: { children: ReactNode }) {
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  const [archivedDirectory, setArchivedDirectory] = useState<string | null>(null);

  const load = useCallback(() => {
    void loadHostState().then(setHost);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  let content: ReactNode;
  if (host.kind === "loading") {
    content = <div className="startup-loading" aria-busy="true" />;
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
    content = children;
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
