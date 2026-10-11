import type { ReactElement } from "react";

import { Button } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { useActivityPresenter } from "./ActivityPresenter";
import { jobStateLabel, pauseAffects, pendingJobsOf, receiptJobOf } from "./editingModel";
import { PendingRequests } from "./PendingRequests";
import { EditingPausedNotice } from "./QueuePausedNotice";
import { useSpecificationEditing } from "./useEditing";

import "./activity.css";

/**
 * What a discussion's composer shows about its agent requests (`agent.md` §2.7, decision 5): its
 * waiting requests as pending items with Edit and Remove; the paused-queue indicator while the
 * pause affects this discussion (decision 3); and a status line for its newest request that no
 * longer waits ("Running", "Failed", …; none for a request that changed nothing) with **Retry** when the core allows it and **Show
 * activity**, which opens the Activity popover on the request. A window without an Activity
 * popover (a detached discussion) offers no Show activity or Show request. The status line is a
 * polite status, so a change is announced.
 */
export function EditingReceipt({
  specificationId,
  conversationId,
  onEditQueued,
}: {
  specificationId: string;
  conversationId: string | null;
  /** Puts a withdrawn request's text back into this composer (Edit on a pending item). */
  onEditQueued?: (instruction: string) => void;
}): ReactElement | null {
  const editing = useSpecificationEditing(specificationId);
  const presenter = useActivityPresenter();
  const { activity, actions, busy } = editing;
  if (activity === null || actions === null) return null;
  // A One session request is in the session's line: the composer's destination and the panel's strip
  // show where it waits, so it is not repeated as an item above the input.
  const pending = pendingJobsOf(activity, conversationId).filter(
    (queued) => queued.session_position === null,
  );
  const newest = receiptJobOf(activity, conversationId);
  // A request that changed nothing has nothing to report or retry.
  const job = newest?.state === "NoChanges" && !newest.can_retry ? null : newest;
  const paused = pauseAffects(activity, conversationId);
  if (pending.length === 0 && job === null && !paused) return null;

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
      {job !== null && (
        <div className="editing-receipt" role="group" aria-label="Request status">
          <span className="editing-receipt-text" role="status">
            {jobStateLabel(job.state)}
          </span>
          {job.can_retry && !paused && (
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
          {presenter !== null && (
            <Button
              size="small"
              variant="borderless"
              onClick={() => {
                presenter.show(job.job_id);
              }}
            >
              Show activity
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
