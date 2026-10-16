import type { ReactElement } from "react";

import { Button } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { useActivityPresenter } from "./ActivityPresenter";
import { jobStateLabel, pauseAffects, pendingJobsOf } from "./editingModel";
import { PendingRequests } from "./PendingRequests";
import { EditingPausedNotice } from "./QueuePausedNotice";
import type { EditingState } from "./useEditing";

import "./activity.css";

/**
 * What a discussion's composer shows about its agent requests (`agent.md` §2.7, decision 5): its
 * waiting requests as pending items with Edit and Remove; the paused-queue indicator while the
 * pause affects this discussion (decision 3); and actionable states of its newest request with
 * **Retry** when the core allows it. Running and Applied are already represented in the transcript
 * and change cards. The composer's run controls own Show activity; a detached discussion has no
 * Activity popover. The status line is a polite status, so a change is announced.
 */
export function EditingReceipt({
  editing,
  job,
  conversationId,
  onEditQueued,
}: {
  editing: EditingState;
  /** The newest visible receipt, selected by the composer for its status and activity action. */
  job: EditingJob | null;
  conversationId: string | null;
  /** Puts a withdrawn request's text back into this composer (Edit on a pending item). */
  onEditQueued?: (instruction: string) => void;
}): ReactElement | null {
  const presenter = useActivityPresenter();
  const { activity, actions, busy } = editing;
  if (activity === null || actions === null) return null;
  const pending = pendingJobsOf(activity, conversationId);
  const paused = pauseAffects(activity, conversationId);
  const showStatus = job !== null && job.state !== "Running" && job.state !== "Applied";
  const retry = job !== null && job.can_retry && !paused;
  if (pending.length === 0 && !showStatus && !retry && !paused) return null;

  const edit = (queued: EditingJob): void => {
    void actions.remove(queued).then((took) => {
      if (took) onEditQueued?.(queued.instruction);
    });
  };

  return (
    <div className="editing-receipt-stack">
      {paused && (
        <EditingPausedNotice
          editing={editing}
          {...(presenter === null
            ? {}
            : {
                onShowRequest: (jobId: string) => {
                  presenter.show(jobId);
                },
              })}
        />
      )}
      <PendingRequests
        jobs={pending}
        busy={busy}
        onRemove={(queued) => {
          void actions.remove(queued);
        }}
        {...(onEditQueued === undefined ? {} : { onEdit: edit })}
      />
      {job !== null && (showStatus || retry) && (
        <div className="editing-receipt" role="group" aria-label="Request status">
          {showStatus && (
            <span className="editing-receipt-text" role="status">
              {jobStateLabel(job.state)}
            </span>
          )}
          {retry && (
            <Button
              size="small"
              variant="borderless"
              disabled={busy}
              title="Run the request again with the same instruction"
              onClick={() => {
                void actions.retry(job);
              }}
            >
              Retry
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
