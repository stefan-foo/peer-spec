import type { ReactElement } from "react";

import { Button } from "../../components";
import { useActivityPresenter } from "./ActivityPresenter";
import { jobStateLabel, receiptJobOf, runNowHelp } from "./editingModel";
import { useRunNow } from "./RunNowDialog";
import { useSpecificationEditing } from "./useEditing";

import "./activity.css";

/**
 * The receipt above a discussion's composer for its newest request that was not skipped
 * (`agent.md` §2.7): "Queued · Queue position N" while it waits (with "Paused" while the queue
 * is), or the request's state; Run now for a waiting Sequential request, enabled by the core's
 * `can_run_now` and behind the same warning as in Activity; and Show activity, which opens the
 * Activity popover on the request. A window without an Activity popover (a detached discussion)
 * offers no Show activity. The text is a polite status, so a change of position is announced.
 */
export function EditingReceipt({
  specificationId,
  conversationId,
}: {
  specificationId: string;
  conversationId: string | null;
}): ReactElement | null {
  const editing = useSpecificationEditing(specificationId);
  const presenter = useActivityPresenter();
  const runNow = useRunNow(editing);
  const job = receiptJobOf(editing.activity, conversationId);
  if (job === null || editing.activity === null) return null;

  const text =
    job.queue_position === null
      ? jobStateLabel(job.state)
      : `Queued · Queue position ${String(job.queue_position)}${editing.activity.paused ? " · Paused" : ""}`;
  return (
    <div className="editing-receipt" role="group" aria-label="Request status">
      <span className="editing-receipt-text" role="status">
        {text}
      </span>
      {job.state === "Queued" && job.mode === "SequentialSessions" && (
        <Button
          size="small"
          variant="borderless"
          disabled={!job.can_run_now || editing.busy}
          title={runNowHelp(job)}
          onClick={() => {
            runNow.request(job);
          }}
        >
          Run now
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
      {runNow.dialog}
    </div>
  );
}
