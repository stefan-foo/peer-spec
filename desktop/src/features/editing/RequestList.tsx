import type { ReactElement } from "react";

import { SelectableList, WorkingText } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { isActiveStatus } from "../agent/runPresentation";
import { jobStateLabel, newestFirst, submittedTimes } from "./editingModel";
import type { EditingState } from "./useEditing";

/**
 * The requests of the specification, newest submission first (`agent.md` §2.4): history and the
 * queue in one list, each with its state, its queue place while it waits, the instruction and the
 * time. The desktop app does not reorder the queue (DESIGN.md 60); waiting requests run in the
 * order they were sent, and the core keeps its reorder command for other interfaces.
 */
export function RequestList({
  editing,
  selectedId,
  onSelect,
}: {
  editing: EditingState;
  selectedId: string | null;
  onSelect: (jobId: string) => void;
}): ReactElement | null {
  const { activity } = editing;
  if (activity === null) return null;

  return (
    <div className="activity-requests">
      <div className="activity-pane-header">
        <h3 className="activity-pane-title">Requests</h3>
        <span className="activity-pane-spacer" />
        <span className="activity-count">
          {`${String(activity.jobs.length)} ${activity.jobs.length === 1 ? "request" : "requests"}`}
        </span>
      </div>
      <SelectableList<EditingJob>
        label="Requests"
        items={newestFirst(activity.jobs)}
        getId={(job) => job.job_id}
        selectedId={selectedId ?? undefined}
        onSelect={onSelect}
        renderItem={(job) => {
          const times = submittedTimes(job.submitted_at);
          return (
            <div className="activity-row" data-attention={job.needs_attention}>
              <div className="ps-list-row-content">
                <div className="ps-list-row-overline">
                  <span className="activity-row-state">
                    {isActiveStatus(job.run.status) ? (
                      <WorkingText>{jobStateLabel(job.state)}</WorkingText>
                    ) : (
                      jobStateLabel(job.state)
                    )}
                  </span>
                  <span>
                    {job.queue_position === null ? "" : `Queue position ${String(job.queue_position)}`}
                  </span>
                </div>
                <div className="ps-list-row-title">{job.instruction}</div>
                <div className="ps-list-row-subtitle" title={times.full}>
                  {times.text}
                </div>
              </div>
            </div>
          );
        }}
      />
    </div>
  );
}
