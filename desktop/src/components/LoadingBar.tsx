import type { ReactElement } from "react";

import "./Loading.css";

/**
 * A 2 px indeterminate bar for content that is loading. By default it lies along the top edge of its
 * nearest positioned ancestor; `inline` draws a short bar in the flow. It appears after the same delay as
 * `LoadingStatus`, so a quick load never flashes it, and says nothing to assistive technology (pair it
 * with a status line or `Progress`).
 */
export function LoadingBar({ placement = "edge" }: { placement?: "edge" | "inline" }): ReactElement {
  return <span className="ps-loading-bar" data-placement={placement} aria-hidden="true" />;
}
