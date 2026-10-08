import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";

import { InlineNotice, LoadingStatus } from "../components";
import { type HostState, loadHostState } from "../ipc/appInfo";
import { listenAppCommands } from "../ipc/appCommands";
import { describeFailure } from "../ipc/host";
import { releaseAndQuit } from "../ipc/shutdown";
import { type AppearanceModel, useAppearance } from "../theme/useAppearance";
import { StoreRefusalScreen } from "./StoreRefusalScreen";
import { commandForKeyboardEvent } from "./appCommands";

import "./startup.css";

/**
 * Decides what the window shows before the application: while the host answers, a blank window
 * (with a delayed "Loading…" when it takes long); when the core refused to open the workbench, the
 * refusal screen (T2.7); otherwise the application. A successful retry or Start fresh loads the
 * application in place, so nothing is lost by a restart. After a Start fresh a dismissible notice
 * names the archive. The saved appearance is read here and applied before the first screen is
 * drawn, so a dark or light choice does not flash the system appearance first; the application
 * receives it for Settings. Until the application mounts its own quit flow, Quit is handled here
 * ({@link useQuitBeforeApplication}).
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

  const showsApplication = host.kind !== "loading" && host.kind !== "failed" && appearance.loaded;
  const quitFailure = useQuitBeforeApplication(!showsApplication);

  let content: ReactNode;
  if (!showsApplication && host.kind !== "failed") {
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
      {quitFailure !== null && (
        <div className="startup-gate-notice">
          <InlineNotice title="Peer Spec could not finish closing its data folder.">
            {quitFailure}
          </InlineNotice>
        </div>
      )}
    </div>
  );
}

/**
 * Quit while the window still loads or shows a refusal screen, before the application mounts its
 * quit flow (`QuitFlowDialogs`, which owns Quit from then on): the quit shortcut and the menu's
 * Quit release the data directory and exit. Nothing the person started can be in flight yet (no
 * draft, no turn), so there is nothing to ask; a refused launch holds no directory, so its release
 * only exits. Returns the release failure, if any; the application then keeps running and its own
 * quit flow, once mounted, can try again or quit anyway.
 */
function useQuitBeforeApplication(active: boolean): string | null {
  const [failure, setFailure] = useState<string | null>(null);
  const quitting = useRef(false);

  useEffect(() => {
    if (!active) return;
    const quit = () => {
      if (quitting.current) return;
      quitting.current = true;
      setFailure(null);
      releaseAndQuit().catch((error: unknown) => {
        quitting.current = false;
        setFailure(describeFailure(error));
      });
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (commandForKeyboardEvent(event) === "quit") {
        event.preventDefault();
        quit();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    let stopListening: (() => void) | null = null;
    let listening = true;
    void listenAppCommands((id) => {
      if (id === "quit") quit();
    }).then((stop) => {
      if (listening) {
        stopListening = stop;
      } else {
        stop();
      }
    });
    return () => {
      listening = false;
      window.removeEventListener("keydown", onKeyDown);
      stopListening?.();
    };
  }, [active]);

  return failure;
}
