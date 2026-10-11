import type { ReactElement } from "react";

import { Button, Icon } from "../../components";
import { type PauseSummary, pauseSummary } from "./editingModel";
import type { EditingState } from "./useEditing";

import "./activity.css";

/** {@link QueuePausedNotice} for a specification's shared editing state; nothing while the queue runs. */
export function EditingPausedNotice({
  editing,
  onShowRequest,
}: {
  editing: EditingState;
  onShowRequest?: (jobId: string) => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  const summary = pauseSummary(activity);
  if (summary === null || actions === null) return null;
  const { retryJob } = summary;
  return (
    <QueuePausedNotice
      summary={summary}
      busy={busy}
      onRetry={() => {
        if (retryJob !== null) void actions.retry(retryJob);
      }}
      onResume={() => {
        void actions.resume(summary.resumeSkips);
      }}
      {...(onShowRequest === undefined ? {} : { onShowRequest })}
    />
  );
}

/**
 * The persistent indicator of a paused queue (decision 3, DESIGN.md 60), shown in Activity and in
 * the composer of every discussion the pause affects: why the queue is paused (the core's typed
 * reason or blocker), how to continue, and the actions. **Retry** runs the failed or rejected
 * request again (only when the core allows it), **Resume** continues (skipping the requests that
 * hold the queue, when the pause is theirs), and **Show request** selects the blocking request in
 * Activity where there is one. It stays until the queue runs again; nothing dismisses it.
 */
export function QueuePausedNotice({
  summary,
  busy,
  onRetry,
  onResume,
  onShowRequest,
}: {
  summary: PauseSummary;
  busy: boolean;
  onRetry: () => void;
  onResume: () => void;
  /** Shows the blocking request; absent where there is no Activity to show it in. */
  onShowRequest?: (jobId: string) => void;
}): ReactElement {
  const { showJobId } = summary;
  return (
    <div className="queue-paused" role="group" aria-label="Queue paused">
      <span className="queue-paused-icon" aria-hidden="true">
        <Icon name="warning" size={14} />
      </span>
      <span className="queue-paused-text" role="status">
        <span className="queue-paused-title">{summary.title}</span>
        <span className="queue-paused-detail">{summary.detail}</span>
      </span>
      <span className="queue-paused-actions">
        {onShowRequest !== undefined && showJobId !== null && (
          <Button
            size="small"
            variant="borderless"
            onClick={() => {
              onShowRequest(showJobId);
            }}
          >
            Show request
          </Button>
        )}
        {summary.retryJob !== null && (
          <Button
            size="small"
            disabled={busy}
            title="Run the request again with the same instruction"
            onClick={onRetry}
          >
            Retry
          </Button>
        )}
        <Button
          size="small"
          disabled={busy}
          title={
            summary.resumeSkips
              ? "Continue with the next request; the request holding the queue is marked skipped"
              : "Start the waiting requests"
          }
          onClick={onResume}
        >
          Resume
        </Button>
      </span>
    </div>
  );
}
