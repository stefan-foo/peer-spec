import { useEffect, useRef } from "react";

import type { EditingActivity } from "../../generated/bindings";

/** Reveals resumed work in the shown discussion without moving a newly opened or unrelated chat. */
export function useResumedWork(
  conversationId: string | null,
  shown: boolean,
  activity: EditingActivity | null,
  workingRunId: string | null,
  reveal: () => void,
): void {
  const previous = useRef<{ conversationId: string | null; paused: boolean } | null>(null);
  const pending = useRef(false);
  useEffect(() => {
    const held = previous.current;
    previous.current = activity === null ? null : { conversationId, paused: activity.paused };
    if (
      !shown ||
      conversationId === null ||
      activity === null ||
      activity.paused ||
      held?.conversationId !== conversationId
    ) {
      pending.current = false;
      return;
    }
    const work = activity.jobs.filter(
      (job) => job.conversation_id === conversationId && (job.state === "Queued" || job.state === "Running"),
    );
    if (held.paused) pending.current = true;
    if (work.length === 0) pending.current = false;
    // The worker's transcript can attach after the queue's resume response. Reveal its actual
    // work line, so rendering it cannot restore the earlier reading position over our scroll.
    if (pending.current && work.some((job) => job.job_id === workingRunId)) {
      pending.current = false;
      reveal();
    }
  }, [conversationId, shown, activity, workingRunId, reveal]);
}
