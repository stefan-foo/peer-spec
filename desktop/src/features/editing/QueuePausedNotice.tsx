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
  const { retryJob, skipJob } = summary;
  return (
    <QueuePausedNotice
      summary={summary}
      busy={busy}
      onRetry={() => {
        if (retryJob !== null) void actions.retry(retryJob);
      }}
      onSkip={() => {
        if (skipJob !== null) void actions.remove(skipJob);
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
 * request again (only when the core allows it), **Skip request** skips one settled blocker while
 * keeping the queue paused, and **Skip and resume** skips the blockers and continues. **Resume**
 * continues a queue whose pause has no skippable blocker, and **Show request** selects the blocking
 * request in Activity where there is one. It stays until the queue runs again; nothing dismisses it.
 */
export function QueuePausedNotice({
  summary,
  busy,
  onRetry,
  onSkip,
  onResume,
  onShowRequest,
}: {
  summary: PauseSummary;
  busy: boolean;
  onRetry: () => void;
  onSkip: () => void;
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
        {summary.skipJob !== null && (
          <Button
            size="small"
            disabled={busy}
            title="Skip only this request and keep the queue paused; its run history stays"
            onClick={onSkip}
          >
            Skip request
          </Button>
        )}
        <Button
          size="small"
          disabled={busy}
          title={
            summary.resumeSkips
              ? "Skip all requests holding this queue and start the next eligible request"
              : "Start the waiting requests"
          }
          onClick={onResume}
        >
          {summary.resumeSkips ? "Skip and resume" : "Resume"}
        </Button>
      </span>
    </div>
  );
}
