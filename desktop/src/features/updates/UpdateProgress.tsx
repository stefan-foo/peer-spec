import type { ReactElement } from "react";

import type { UpdateState } from "../../generated/bindings";

/**
 * The progress bar of a running download; determinate while the total size is known. Renders
 * nothing in any other state.
 */
export function UpdateProgress({ state }: { state: UpdateState }): ReactElement | null {
  if (state.kind !== "downloading") return null;
  return (
    <progress
      className="update-progress"
      aria-label="Download progress"
      max={state.total ?? undefined}
      value={state.total === null ? undefined : state.downloaded}
    />
  );
}
