import { type ReactElement, useEffect, useState } from "react";

import { LoadingBar } from "./LoadingBar";
import "./LoadingStatus.css";

/** How long work runs before "Loading…" appears, so quick loads do not flash it. */
export const loadingDelayMs = 300;

/** Props of {@link LoadingStatus}. */
export interface LoadingStatusProps {
  /** What is loading, for example "Loading document…"; defaults to "Loading…". */
  children?: string;
  /** Draws a short loading bar above the text, for a pane that waits as a whole. */
  bar?: boolean;
}

/**
 * A polite status line for work that has not finished yet. It says nothing for the first
 * {@link loadingDelayMs}, so a quick load never flashes it, and the region stays mounted so screen
 * readers announce the text when it appears. Mount it only while loading.
 */
export function LoadingStatus({ children = "Loading…", bar = false }: LoadingStatusProps): ReactElement {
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
      {bar && <LoadingBar placement="inline" />}
      {visible ? children : ""}
    </p>
  );
}
