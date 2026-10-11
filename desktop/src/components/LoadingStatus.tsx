import { type ReactElement, useEffect, useState } from "react";

import "./LoadingStatus.css";

/** How long work runs before "Loading…" appears, so quick loads do not flash it. */
export const loadingDelayMs = 300;

/** Props of {@link LoadingStatus}. */
export interface LoadingStatusProps {
  /** What is loading, for example "Loading document…"; defaults to "Loading…". */
  children?: string;
}

/**
 * A polite status line for work that has not finished yet. It says nothing for the first
 * {@link loadingDelayMs}, so a quick load never flashes it, and the region stays mounted so screen
 * readers announce the text when it appears. Mount it only while loading.
 */
export function LoadingStatus({ children = "Loading…" }: LoadingStatusProps): ReactElement {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setVisible(true);
    }, loadingDelayMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  return (
    <p className="ps-loading-status" role="status" aria-busy="true">
      {visible ? children : ""}
    </p>
  );
}
