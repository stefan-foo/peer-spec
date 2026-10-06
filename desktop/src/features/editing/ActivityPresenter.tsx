import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

/** Who may open the Activity popover and which request it shows. */
export interface ActivityPresenter {
  open: boolean;
  /** The request the popover shows in detail; `null` selects none. */
  selectedJobId: string | null;
  /** Opens the popover, on `jobId` when one is named (a receipt names its request). */
  show: (jobId?: string | null) => void;
  /** Selects a request without changing whether the popover is open. */
  select: (jobId: string | null) => void;
  close: () => void;
  toggle: () => void;
}

const ActivityPresenterContext = createContext<ActivityPresenter | null>(null);

/**
 * Owns the state of the main window's Activity popover, so the toolbar button that anchors it and
 * the composers whose receipts say "Show activity" agree on it. The detached discussion windows
 * have no popover and no provider: `useActivityPresenter` returns `null` there, and their
 * receipts offer no Show activity.
 */
export function ActivityPresenterProvider({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [selectedJobId, setSelectedJobId] = useState<string | null>(null);
  const show = useCallback((jobId?: string | null) => {
    if (jobId !== undefined) setSelectedJobId(jobId);
    setOpen(true);
  }, []);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const toggle = useCallback(() => {
    setOpen((value) => !value);
  }, []);
  const value = useMemo<ActivityPresenter>(
    () => ({ open, selectedJobId, show, select: setSelectedJobId, close, toggle }),
    [open, selectedJobId, show, close, toggle],
  );
  return <ActivityPresenterContext.Provider value={value}>{children}</ActivityPresenterContext.Provider>;
}

/** The window's Activity presenter, or `null` in a window that has no Activity popover. */
export function useActivityPresenter(): ActivityPresenter | null {
  return useContext(ActivityPresenterContext);
}
