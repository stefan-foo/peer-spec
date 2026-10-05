import { useState } from "react";

import { Button, Icon, InlineNotice } from "../components";
import { ModalDialog } from "../features/projects/ModalDialog";
import type { WorkbenchFailure } from "../generated/bindings";
import { describeFailure } from "../ipc/host";
import { quitApplication, retryOpen, startFresh } from "../ipc/startup";
import { WindowControls } from "./WindowControls";
import { dragRegion } from "./WindowToolbar";
import { refusalView } from "./refusalView";
import { windowChromeFor } from "./windowChrome";
import { currentPlatform } from "../theme/platform";

import "../features/projects/projects.css";
import "./WindowToolbar.css";
import "./startup.css";

const chrome = windowChromeFor(currentPlatform);

interface StoreRefusalScreenProps {
  failure: WorkbenchFailure;
  /** The workbench opened (a retry or Start fresh succeeded): load the application. */
  onOpened: (archivedDirectory: string | null) => void;
}

/**
 * Replaces the whole window when the core refused to open the data directory (SCN-238, T2.7), as
 * the native app's store refusal screen does: a title and explanation from the core's typed
 * refusal, the directory (and holder or reason) as selectable text, and the actions that apply:
 * Retry (in use, not writable), Start fresh (earlier data; after a confirmation) and Quit. The
 * title bar stays so the window can still be moved and closed.
 */
export function StoreRefusalScreen({ failure, onOpened }: StoreRefusalScreenProps) {
  const view = refusalView(failure);
  const [busy, setBusy] = useState(false);
  const [attemptFailure, setAttemptFailure] = useState<string | null>(null);
  const [confirmingStartFresh, setConfirmingStartFresh] = useState(false);

  const retry = async () => {
    setBusy(true);
    setAttemptFailure(null);
    try {
      await retryOpen();
      onOpened(null);
    } catch (error: unknown) {
      setAttemptFailure(describeFailure(error));
      setBusy(false);
    }
  };

  const confirmStartFresh = async () => {
    setBusy(true);
    setAttemptFailure(null);
    try {
      const fresh = await startFresh();
      onOpened(fresh.archived_directory);
    } catch (error: unknown) {
      setConfirmingStartFresh(false);
      setAttemptFailure(describeFailure(error));
      setBusy(false);
    }
  };

  return (
    <div className="startup" data-chrome={chrome}>
      <header className="titlebar titlebar-startup" {...dragRegion(chrome)}>
        <span className="toolbar-app-name">Peer Spec</span>
        <div className="toolbar-flexible-space" />
        {chrome === "custom" && <WindowControls />}
      </header>
      <main className="startup-body">
        <section className="startup-card" aria-labelledby="startup-title">
          <span className="startup-icon">
            <Icon name="warning" size={40} />
          </span>
          <h1 id="startup-title" className="startup-title">
            {view.title}
          </h1>
          <p className="startup-explanation">{view.explanation}</p>
          {view.detail.length > 0 && <pre className="startup-detail">{view.detail.join("\n")}</pre>}
          {attemptFailure !== null && (
            <InlineNotice title="The action did not finish">{attemptFailure}</InlineNotice>
          )}
          <div className="startup-actions">
            {view.canRetry && (
              <Button variant="prominent" disabled={busy} onClick={() => void retry()}>
                Retry
              </Button>
            )}
            {view.canStartFresh && (
              <Button
                variant="prominent"
                disabled={busy}
                onClick={() => {
                  setConfirmingStartFresh(true);
                }}
              >
                Start fresh…
              </Button>
            )}
            <Button disabled={busy} onClick={() => void quitApplication()}>
              Quit Peer Spec
            </Button>
          </div>
        </section>
      </main>
      {confirmingStartFresh && (
        <ModalDialog
          title="Start fresh?"
          busy={busy}
          onCancel={() => {
            setConfirmingStartFresh(false);
          }}
        >
          <div className="dialog-form">
            <p className="dialog-note">
              The earlier data folder is renamed to a dated archive beside it, and a new data folder is
              created at the same path. Nothing is deleted.
            </p>
            <div className="dialog-actions">
              <Button
                disabled={busy}
                onClick={() => {
                  setConfirmingStartFresh(false);
                }}
              >
                Cancel
              </Button>
              <Button variant="prominent" disabled={busy} onClick={() => void confirmStartFresh()}>
                Start fresh
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </div>
  );
}
