import type { ReactElement } from "react";

import { Button } from "../../components";
import { progressText } from "./repositoryModel";
import type { RepositoryOperation } from "./useRepositoryOperation";

/**
 * The status and Cancel button of the running Git command, for a dialog's action row (the native
 * sheets' "Updating Git…" and Cancel). The status is one polite live region that stays mounted, so
 * a screen reader announces each phase Git reports; the bar is determinate while Git knows the
 * total. Nothing renders but the empty region while no command runs.
 */
export function OperationControls({ operation }: { operation: RepositoryOperation }): ReactElement {
  const { running, cancel } = operation;
  const progress = running?.progress ?? null;
  const total = progress !== null && progress.total !== null && progress.total > 0 ? progress.total : null;
  return (
    <>
      <span className="repository-operation" role="status">
        {running !== null && (
          <>
            <progress
              className="repository-progress"
              aria-label={running.label}
              max={total ?? undefined}
              value={total === null ? undefined : progress?.completed}
            />
            <span className="repository-operation-text">
              {running.cancelling ? "Stopping Git…" : progressText(running.label, progress)}
            </span>
          </>
        )}
      </span>
      {running !== null && (
        <Button disabled={running.cancelling} title="Stop the running Git command" onClick={cancel}>
          Cancel
        </Button>
      )}
    </>
  );
}
