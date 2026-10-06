import type { ReactElement } from "react";

import { Button } from "../../components";
import { progressFigure, progressPhase } from "./repositoryModel";
import type { RepositoryOperation } from "./useRepositoryOperation";

/**
 * The status and Cancel button of the running Git command, for a dialog's action row (the native
 * sheets' "Updating Git…" and Cancel). The phase is one polite live region that stays mounted, so
 * a screen reader announces each phase Git reports but not every percent; the percent is on the
 * progress bar (`value` and `max`, which assistive technology reads as its value) and shown
 * beside the phase. The bar is determinate while Git knows the total. Nothing renders but the
 * region, empty or with `idleStatus`, while no command runs.
 */
export function OperationControls({
  operation,
  idleStatus = "",
}: {
  operation: RepositoryOperation;
  /** What the region says while no command runs (the Git dialog's "Reading worktree…"). */
  idleStatus?: string;
}): ReactElement {
  const { running, cancel } = operation;
  const progress = running?.progress ?? null;
  const total = progress !== null && progress.total !== null && progress.total > 0 ? progress.total : null;
  const figure = progressFigure(progress);
  return (
    <>
      <span className="repository-operation">
        {running !== null && (
          <progress
            className="repository-progress"
            aria-label={running.label}
            max={total ?? undefined}
            value={total === null ? undefined : progress?.completed}
          />
        )}
        <span className="repository-operation-text">
          <span role="status">
            {running === null
              ? idleStatus
              : running.cancelling
                ? "Stopping Git…"
                : progressPhase(running.label, progress)}
          </span>
          {running !== null && !running.cancelling && figure !== null && (
            <span aria-hidden="true"> {figure}</span>
          )}
        </span>
      </span>
      {running !== null && (
        <Button disabled={running.cancelling} title="Stop the running Git command" onClick={cancel}>
          Cancel
        </Button>
      )}
    </>
  );
}
