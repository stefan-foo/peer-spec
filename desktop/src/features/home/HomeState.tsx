import { type ReactNode, createContext, useContext, useMemo, useState } from "react";

import { type StartDrafts, useStartDrafts } from "./useStartDrafts";
import { type WaitingForYou, useWaitingForYou } from "./useWaitingForYou";

/** What Home keeps while it is not shown. */
export interface HomeState {
  /** What waits for the person across the catalog: the strip's rows and the sidebar's count. */
  waiting: WaitingForYou;
  /** The strip shows every row read instead of the first few. */
  waitingExpanded: boolean;
  setWaitingExpanded: (expanded: boolean) => void;
  /** The project the start composer posts to, last chosen in its menu or the sidebar; `null` before any. */
  composerProjectId: string | null;
  chooseComposerProject: (projectId: string) => void;
  /** Text written before a project was chosen; it moves into the chosen project's composer. */
  unboundText: string;
  setUnboundText: (text: string) => void;
  /** The start composer of each chosen project. */
  startDrafts: StartDrafts;
}

const HomeContext = createContext<HomeState | null>(null);

/**
 * Home's state for the window's lifetime. It owns the window's single read of the discussions
 * that wait (`useWaitingForYou`), shared with Agent Status and the sidebar count while Home is
 * not shown, keeps whether the strip is expanded across navigation, and keeps the start
 * composer's project and each project's start composer, so leaving Home keeps what was written.
 */
export function HomeProvider({ children }: { children: ReactNode }) {
  const [waitingExpanded, setWaitingExpanded] = useState(false);
  const [composerProjectId, chooseComposerProject] = useState<string | null>(null);
  const [unboundText, setUnboundText] = useState("");
  const waiting = useWaitingForYou();
  const startDrafts = useStartDrafts();
  const value = useMemo<HomeState>(
    () => ({
      waiting,
      waitingExpanded,
      setWaitingExpanded,
      composerProjectId,
      chooseComposerProject,
      unboundText,
      setUnboundText,
      startDrafts,
    }),
    [waiting, waitingExpanded, composerProjectId, unboundText, startDrafts],
  );
  return <HomeContext.Provider value={value}>{children}</HomeContext.Provider>;
}

/** Home's state; use inside a {@link HomeProvider}. */
export function useHome(): HomeState {
  const state = useContext(HomeContext);
  if (state === null) throw new Error("useHome needs a HomeProvider");
  return state;
}
