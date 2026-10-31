import type { ReactElement } from "react";

import { Button } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { useActivityPresenter } from "./ActivityPresenter";
import { pauseAffects, pendingJobsOf } from "./editingModel";
import { PendingRequests } from "./PendingRequests";
import { EditingPausedNotice } from "./QueuePausedNotice";
import type { EditingState } from "./useEditing";

import "./activity.css";

/**
 * What a discussion's composer shows about its agent requests (`agent.md` §2.7, decision 5): its
 * waiting requests as pending items with Edit and Remove; the paused-queue indicator while the
 * pause affects this discussion (decision 3); and **Retry** for its newest request when the core
 * allows it, except for a request the person stopped: the composer's continue is the one way on
 * after a stop. A request's state is not repeated here as text: the transcript, change cards and
 * questions already show it. Edit history opens from Agent work in the toolbar.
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
  /**
   * Takes a waiting request back into this composer's draft (Edit on a pending item); resolves
   * whether it was taken back.
   */
  onEditQueued?: (job: EditingJob) => Promise<boolean>;
}): ReactElement | null {
  const presenter = useActivityPresenter();
  const { activity, actions, busy } = editing;
  if (activity === null || actions === null) return null;
  const pending = pendingJobsOf(activity, conversationId);
  const paused = pauseAffects(activity, conversationId);
  const retry = job !== null && job.can_retry && job.state !== "Cancelled" && !paused;
  if (pending.length === 0 && !retry && !paused) return null;

  const edit = (queued: EditingJob): void => {
    if (onEditQueued === undefined) return;
    void actions.takeBack(() => onEditQueued(queued));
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
      {retry && (
        <div className="editing-receipt" role="group" aria-label="Request">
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
        </div>
      )}
    </div>
  );
}
