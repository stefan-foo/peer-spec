import type { ReactElement } from "react";

import { Icon, IconButton } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { instructionExcerpt } from "./editingModel";

import "./activity.css";

/**
 * A discussion's waiting requests as compact pending items right above its composer (decision 5,
 * DESIGN.md 60), the way Claude Code shows messages typed while the agent works: each runs on its
 * own when the queue reaches it. Before it starts, **Edit** takes it out of the queue and puts its
 * text back into the composer as a draft, and **Remove** takes it out of the queue; neither pauses
 * anything. The queue position is the core's. Renders nothing without waiting requests.
 */
export function PendingRequests({
  jobs,
  busy,
  onEdit,
  onRemove,
}: {
  /** The discussion's waiting requests, in queue order. */
  jobs: readonly EditingJob[];
  busy: boolean;
  /** Withdraws the request and returns its text to the composer; absent where no composer can take it. */
  onEdit?: (job: EditingJob) => void;
  onRemove: (job: EditingJob) => void;
}): ReactElement | null {
  if (jobs.length === 0) return null;
  return (
    <ul className="pending-requests" aria-label="Queued requests">
      {jobs.map((job) => {
        const excerpt = instructionExcerpt(job.instruction, 120);
        return (
          <li key={job.job_id} className="pending-request" title={job.instruction}>
            <span className="pending-request-text">{excerpt}</span>
            <span className="pending-request-position">
              {job.queue_position === null ? "Queued" : `Queued · ${String(job.queue_position)}`}
            </span>
            {onEdit !== undefined && (
              <IconButton
                size="small"
                variant="borderless"
                label={`Edit queued request “${instructionExcerpt(job.instruction, 30)}”`}
                title="Take this request out of the queue and edit it in the composer"
                icon={<Icon name="rename" size={12} />}
                disabled={busy}
                onClick={() => {
                  onEdit(job);
                }}
              />
            )}
            <IconButton
              size="small"
              variant="borderless"
              label={`Remove queued request “${instructionExcerpt(job.instruction, 30)}”`}
              title="Remove this request from the queue; its comment stays in the discussion"
              icon={<Icon name="close" size={12} />}
              disabled={busy}
              onClick={() => {
                onRemove(job);
              }}
            />
          </li>
        );
      })}
    </ul>
  );
}
