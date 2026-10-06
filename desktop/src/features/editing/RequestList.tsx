import { type DragEvent, type KeyboardEvent, type ReactElement, useEffect, useRef, useState } from "react";

import { Icon, IconButton, SelectableList } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { isActiveStatus } from "../agent/runPresentation";
import { jobStateLabel, movedBefore, movedBy, newestFirst, queueOrder, submittedTimes } from "./editingModel";
import type { EditingState } from "./useEditing";

/** The drag payload type of a request, so other drags are ignored. */
const jobDragType = "application/x-peer-spec-editing-job";

/**
 * The requests of the specification, newest submission first, with the queue arrows
 * (`agent.md` §2.4). A waiting request moves with the arrows, with Alt+Up and Alt+Down in the list,
 * or by dragging it before another waiting request (not in Parallel sessions); every way ends in
 * one reorder command with the whole new order. Whether a move keeps each request after its
 * required result is the core's flag on the request (`can_move_earlier`, `can_move_later`), and the
 * core refuses an order that breaks it. The new place is announced.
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
  const { activity, actions, busy } = editing;
  const [dragged, setDragged] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const previous = useRef<{ id: string | null; position: number | null }>({ id: null, position: null });

  const selected = activity?.jobs.find((job) => job.job_id === selectedId) ?? null;
  const position = selected?.queue_position ?? null;
  useEffect(() => {
    const before = previous.current;
    if (
      selectedId !== null &&
      before.id === selectedId &&
      position !== null &&
      before.position !== position
    ) {
      setAnnouncement(`Queue position ${String(position)}`);
    }
    previous.current = { id: selectedId, position };
  }, [selectedId, position]);

  if (activity === null) return null;
  const order = queueOrder(activity.jobs);
  const ordered = activity.effective_mode !== "ParallelSessions";
  const canMoveEarlier =
    !busy && selected !== null && selected.queue_position !== null && selected.can_move_earlier;
  const canMoveLater =
    !busy && selected !== null && selected.queue_position !== null && selected.can_move_later;

  const move = (job: EditingJob, offset: -1 | 1): void => {
    const next = movedBy(order, job.job_id, offset);
    if (next !== null) void actions?.reorder(next);
  };

  const onKeyDownCapture = (event: KeyboardEvent<HTMLElement>): void => {
    if (!event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown") || selected === null) return;
    // Alt with an arrow moves the selected request; it never changes the selection.
    event.preventDefault();
    event.stopPropagation();
    const offset = event.key === "ArrowUp" ? -1 : 1;
    if (offset === -1 ? canMoveEarlier : canMoveLater) move(selected, offset);
  };

  const endDrag = (): void => {
    setDragged(null);
    setDropTarget(null);
  };

  return (
    <div className="activity-requests" onKeyDownCapture={onKeyDownCapture}>
      <div className="activity-pane-header">
        <h3 className="activity-pane-title">Requests</h3>
        <span className="activity-pane-spacer" />
        <IconButton
          variant="borderless"
          size="small"
          label="Move earlier in queue"
          title="Move the selected queued request earlier without crossing its required result (Alt+Up)"
          icon={<Icon name="moveUp" size={14} />}
          disabled={!canMoveEarlier}
          onClick={() => {
            if (selected !== null) move(selected, -1);
          }}
        />
        <IconButton
          variant="borderless"
          size="small"
          label="Move later in queue"
          title="Move the selected queued request later without crossing a request that requires its result (Alt+Down)"
          icon={
            <span className="activity-flip">
              <Icon name="moveUp" size={14} />
            </span>
          }
          disabled={!canMoveLater}
          onClick={() => {
            if (selected !== null) move(selected, 1);
          }}
        />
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
          const draggable = ordered && job.queue_position !== null && !busy;
          const times = submittedTimes(job.submitted_at);
          const target = dragged !== null && dropTarget === job.job_id;
          return (
            <div
              className="activity-row"
              data-attention={job.needs_attention}
              data-drop-target={target}
              draggable={draggable}
              onDragStart={(event: DragEvent<HTMLElement>) => {
                if (!draggable) return;
                event.dataTransfer.setData(jobDragType, job.job_id);
                event.dataTransfer.effectAllowed = "move";
                setDragged(job.job_id);
              }}
              onDragEnd={endDrag}
              onDragOver={(event) => {
                if (dragged === null || dragged === job.job_id || job.queue_position === null) return;
                event.preventDefault();
                event.dataTransfer.dropEffect = "move";
                setDropTarget(job.job_id);
              }}
              onDragLeave={() => {
                if (dropTarget === job.job_id) setDropTarget(null);
              }}
              onDrop={(event) => {
                event.preventDefault();
                const next = dragged === null ? null : movedBefore(order, dragged, job.job_id);
                endDrag();
                if (next !== null) void actions?.reorder(next);
              }}
            >
              <div className="ps-list-row-content">
                <div className="ps-list-row-overline">
                  <span className="activity-row-state">
                    {isActiveStatus(job.run.status) ? (
                      <span className="composer-progress" aria-hidden="true" />
                    ) : null}
                    {jobStateLabel(job.state)}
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
      <span className="ps-visually-hidden" role="status">
        {announcement}
      </span>
    </div>
  );
}
