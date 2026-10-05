import { type ReactNode, createContext, useContext, useEffect, useState } from "react";

import { followChanges, latestChangeSequence } from "../ipc/changes";
import { describeFailure, hasHost } from "../ipc/host";
import { EntityCache } from "./entityCache";

/** The state of this window's change feed. */
export type ChangeFeedStatus =
  | { kind: "starting" }
  | { kind: "following" }
  // The core ended the feed (for example the workbench closed); snapshots no longer refresh.
  | { kind: "ended"; message: string }
  // The feed could not start.
  | { kind: "failed"; message: string }
  | { kind: "no_host" };

interface WorkbenchData {
  cache: EntityCache;
  /**
   * True once the change sequence has been read, so snapshots loaded from now on are covered by
   * the feed (design §3: read `latest_change_sequence` before loading snapshots).
   */
  ready: boolean;
  feed: ChangeFeedStatus;
}

const WorkbenchDataContext = createContext<WorkbenchData | null>(null);

/**
 * Owns this window's entity cache and change feed (T2.3). Reads the latest change sequence, then
 * lets data hooks load their snapshots, then follows changes after that sequence over a host
 * channel and applies every notice to the cache. The host ends the loop when the window closes.
 */
export function WorkbenchDataProvider({ children }: { children: ReactNode }) {
  const [cache] = useState(() => new EntityCache());
  const [ready, setReady] = useState(false);
  const [feed, setFeed] = useState<ChangeFeedStatus>(() =>
    hasHost() ? { kind: "starting" } : { kind: "no_host" },
  );

  useEffect(() => {
    if (!hasHost()) {
      return;
    }
    // The cleanup ends this effect while the awaits below are pending.
    let active = true;
    const isActive = () => active;
    const start = async () => {
      const sequence = await latestChangeSequence();
      if (!isActive()) {
        return;
      }
      setReady(true);
      await followChanges(sequence, (event) => {
        if (!isActive()) {
          return;
        }
        if ("Notices" in event) {
          cache.apply(event.Notices.notices);
        } else {
          setFeed({ kind: "ended", message: event.Ended.failure.message });
        }
      });
      if (isActive()) {
        setFeed({ kind: "following" });
      }
    };
    start().catch((error: unknown) => {
      if (isActive()) {
        // Snapshots still load; they only stop refreshing on their own.
        setReady(true);
        setFeed({ kind: "failed", message: describeFailure(error) });
      }
    });
    return () => {
      active = false;
    };
  }, [cache]);

  return (
    <WorkbenchDataContext.Provider value={{ cache, ready, feed }}>{children}</WorkbenchDataContext.Provider>
  );
}

/** This window's cache, readiness and feed status. */
export function useWorkbenchData(): WorkbenchData {
  const data = useContext(WorkbenchDataContext);
  if (data === null) {
    throw new Error("useWorkbenchData needs a WorkbenchDataProvider");
  }
  return data;
}
