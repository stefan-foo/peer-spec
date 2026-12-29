import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";

import { Button, InlineNotice, LoadingStatus, ModalDialog } from "../components";
import { useQuestionRegistry } from "../features/agent/QuestionSessions";
import { useComposerRegistry } from "../features/composer/ComposerSessions";
import { prepareShutdown, releaseAndQuit, stopAllAgents } from "../ipc/shutdown";
import { quitApplication } from "../ipc/startup";
import { installUpdate } from "../ipc/updates";
import { takeCloseRequests } from "../ipc/window";
import { currentPlatform } from "../theme/platform";
import { useAppCommand } from "./appCommands";
import { QuitFlow, type QuitPurpose } from "./quitFlow";

import "./quitFlow.css";

/** The mounted flow, which {@link requestQuitFlow} starts; `null` while the main window has none. */
let mountedFlow: QuitFlow | null = null;

/**
 * Starts the main window's quit flow from outside the dialogs: the update UI runs it with purpose
 * `update` once an update is ready (SPEC-013 D10). The flow is the main window's only one, so a
 * request while it runs or asks is the same request.
 */
export function requestQuitFlow(purpose: QuitPurpose): void {
  mountedFlow?.request(purpose);
}

/**
 * The main window's quit flow and its dialogs (T3.5). Quit (the menu, Ctrl+Q or Cmd+Q) starts it
 * everywhere; on Windows and Linux closing the main window starts it too, while on macOS the host
 * hides the window instead and the application keeps running (`app_windows.rs`). Detached
 * discussion windows close without it. Installing an update starts it too, worded for the update
 * ({@link requestQuitFlow}). Mount once, in the main window, inside the composer and
 * question sessions, whose drafts it saves before the data directory is released.
 */
export function QuitFlowDialogs() {
  const composers = useComposerRegistry();
  const questions = useQuestionRegistry();
  const prepareDrafts = useCallback(async () => {
    const [composed, answered] = await Promise.all([composers.prepareToQuit(), questions.prepareToQuit()]);
    return composed && answered;
  }, [composers, questions]);
  return <QuitDialogs prepareDrafts={prepareDrafts} />;
}

/** The quit flow with its dialogs; `prepareDrafts` saves open drafts and says whether all were saved. */
export function QuitDialogs({ prepareDrafts }: { prepareDrafts: () => Promise<boolean> }) {
  const flow = useMemo(
    () =>
      new QuitFlow({
        prepareShutdown,
        stopAllAgents,
        prepareDrafts,
        releaseAndQuit,
        installUpdate,
        quitNow: quitApplication,
      }),
    [prepareDrafts],
  );
  const stage = useSyncExternalStore(flow.subscribe, flow.getSnapshot);
  const request = useCallback(() => {
    flow.request();
  }, [flow]);
  useEffect(() => {
    mountedFlow = flow;
    return () => {
      if (mountedFlow === flow) mountedFlow = null;
    };
  }, [flow]);
  useAppCommand("quit", request);

  useEffect(() => {
    // macOS keeps running when its last window closes; the host hides the window.
    if (currentPlatform === "macos") return;
    let stop: (() => void) | null = null;
    let active = true;
    void takeCloseRequests(request).then((stopListening) => {
      if (active) {
        stop = stopListening;
      } else {
        stopListening();
      }
    });
    return () => {
      active = false;
      stop?.();
    };
  }, [request]);

  const keepWorking = () => {
    flow.cancel();
  };

  switch (stage.kind) {
    case "idle":
    case "checking":
      return null;
    case "quitting":
      // Quitting with nothing in flight is immediate; after a warning, stopping can take a while.
      return stage.warned ? (
        <ModalDialog
          title={stage.purpose === "update" ? "Installing the update" : "Quitting PeerSpec"}
          onCancel={() => undefined}
          busy
          className="quit-dialog"
        >
          <LoadingStatus>Stopping sessions and saving drafts…</LoadingStatus>
        </ModalDialog>
      ) : null;
    case "confirming":
      return (
        <ModalDialog title={stage.warning.title} onCancel={keepWorking} className="quit-dialog">
          <div className="dialog-form">
            <p className="dialog-note">{stage.warning.message}</p>
            {stage.warning.lines.length > 0 && (
              <ul className="quit-warning-lines">
                {stage.warning.lines.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            )}
            <div className="dialog-actions">
              <Button
                onClick={() => {
                  flow.confirm();
                }}
              >
                {stage.warning.confirmLabel}
              </Button>
              <Button variant="prominent" onClick={keepWorking} autoFocus>
                Keep working
              </Button>
            </div>
          </div>
        </ModalDialog>
      );
    case "unsavedDrafts":
      return (
        <ModalDialog
          title="Some draft text could not be saved."
          onCancel={keepWorking}
          className="quit-dialog"
        >
          <div className="dialog-form">
            <p className="dialog-note">
              Keep PeerSpec open to retry saving.{" "}
              {stage.purpose === "update" ? "Updating now" : "Quitting now"} discards unsaved changes.
            </p>
            <div className="dialog-actions">
              <Button
                onClick={() => {
                  flow.quitWithoutSaving();
                }}
              >
                {stage.purpose === "update" ? "Update without saving" : "Quit without saving"}
              </Button>
              <Button variant="prominent" onClick={keepWorking} autoFocus>
                Keep working
              </Button>
            </div>
          </div>
        </ModalDialog>
      );
    case "failed":
      return (
        <ModalDialog title={stage.failure.title} onCancel={keepWorking} className="quit-dialog">
          <div className="dialog-form">
            <InlineNotice>{stage.failure.message}</InlineNotice>
            <div className="dialog-actions">
              {stage.failure.mayQuitAnyway && (
                <Button
                  variant={stage.failure.mayKeepWorking ? "bordered" : "prominent"}
                  autoFocus={!stage.failure.mayKeepWorking}
                  onClick={() => {
                    flow.quitAnyway();
                  }}
                >
                  {stage.failure.mayKeepWorking ? "Quit anyway" : "Quit"}
                </Button>
              )}
              {stage.failure.mayKeepWorking && (
                <Button variant="prominent" onClick={keepWorking} autoFocus>
                  Keep working
                </Button>
              )}
            </div>
          </div>
        </ModalDialog>
      );
  }
}
