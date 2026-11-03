import type { ReactElement } from "react";

import "./Loading.css";

/**
 * Text that says an agent works, with the app's one shimmer: "Cooking…" for an agent's turn, "Working…"
 * elsewhere. It is still under Reduce Motion and in forced colours. Give its container the status role
 * where it is the only announcement.
 */
export function WorkingText({ children = "Working…" }: { children?: string }): ReactElement {
  return <span className="ps-working-text">{children}</span>;
}
