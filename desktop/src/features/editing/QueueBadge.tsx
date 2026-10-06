import { type ReactElement, useMemo } from "react";

import { useSpecificationEditing } from "./useEditing";

import "./activity.css";

/**
 * The position a discussion's waiting request holds in its specification's queue, shown as a small
 * capsule on list rows and tabs (`QueuedSessionBadge`: monospaced digits, secondary fill). The
 * position is the core's; the digit is hidden from assistive technology, which hears "Queued,
 * position N" instead.
 */
export function QueueBadge({ position }: { position: number }): ReactElement {
  const text = `Queued, position ${String(position)}`;
  return (
    <span className="queue-badge" title={text}>
      <span aria-hidden="true">{position}</span>
      <span className="ps-visually-hidden">{text}</span>
    </span>
  );
}

/**
 * The queue position of each discussion of the specification that has a waiting request, keyed by
 * discussion id. Follows the shared editing activity, so a list row or tab changes when the queue
 * does and nothing is polled.
 */
export function useQueuePositions(specificationId: string | null): ReadonlyMap<string, number> {
  const { activity } = useSpecificationEditing(specificationId);
  return useMemo(() => {
    const positions = new Map<string, number>();
    for (const job of activity?.jobs ?? []) {
      if (job.queue_position !== null && !positions.has(job.conversation_id)) {
        positions.set(job.conversation_id, job.queue_position);
      }
    }
    return positions;
  }, [activity]);
}
