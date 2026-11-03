import type { ReactElement } from "react";

import { Progress } from "../../components";
import type { UpdateState } from "../../generated/bindings";

/**
 * The progress bar of a running download; determinate while the total size is known. Renders
 * nothing in any other state.
 */
export function UpdateProgress({ state }: { state: UpdateState }): ReactElement | null {
  if (state.kind !== "downloading") return null;
  return (
    <Progress
      className="update-progress"
      label="Download progress"
      value={state.downloaded}
      total={state.total}
    />
  );
}
