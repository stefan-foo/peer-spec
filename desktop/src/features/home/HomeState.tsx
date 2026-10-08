import { type ReactNode, createContext, useContext, useMemo, useState } from "react";

import { waitingCollapsedCount, waitingExpandedLimit } from "./homeModel";
import { type WaitingForYou, useWaitingForYou } from "./useWaitingForYou";

/** What Home keeps while it is not shown. */
export interface HomeState {
  /** What waits for the person across the catalog: the strip's rows and the sidebar's count. */
  waiting: WaitingForYou;
  /** The strip shows every waiting discussion instead of the first few. */
  waitingExpanded: boolean;
  setWaitingExpanded: (expanded: boolean) => void;
}

const HomeContext = createContext<HomeState | null>(null);

/**
 * Home's state for the window's lifetime. It owns the window's single read of the discussions
 * that wait (`useWaitingForYou`), because the sidebar's Home row counts them while Home itself is
 * not shown, and keeps whether the strip is expanded across navigation.
 */
export function HomeProvider({ children }: { children: ReactNode }) {
  const [waitingExpanded, setWaitingExpanded] = useState(false);
  const waiting = useWaitingForYou(waitingExpanded ? waitingExpandedLimit : waitingCollapsedCount);
  const value = useMemo<HomeState>(
    () => ({ waiting, waitingExpanded, setWaitingExpanded }),
    [waiting, waitingExpanded],
  );
  return <HomeContext.Provider value={value}>{children}</HomeContext.Provider>;
}

/** Home's state; use inside a {@link HomeProvider}. */
export function useHome(): HomeState {
  const state = useContext(HomeContext);
  if (state === null) throw new Error("useHome needs a HomeProvider");
  return state;
}
