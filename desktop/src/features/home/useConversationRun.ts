import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import { conversationSnapshot } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** A discussion's turn in progress, as its row reads it. */
export interface ConversationRun {
  /** The run in progress, or `null` when the discussion has none (or it was not read yet). */
  runId: string | null;
  failure: string | null;
  refresh: () => void;
}

const conversationKey = (id: string): string => entityKeys.conversation(id);

/**
 * Follows the turn in progress of one discussion (`conversation_snapshot.active_run_id`): read when
 * the row appears and again when the discussion or the run changes, so Stop and the question form
 * appear and go away with the turn. Pass `null` to read nothing.
 */
export function useConversationRun(conversationId: string | null): ConversationRun {
  const { cache } = useWorkbenchData();
  const [read, setRead] = useState<{ id: string; runId: string | null; failure: string | null } | null>(null);
  const refresh = useCoalescedRead(conversationId, conversationKey, async (id, current) => {
    try {
      const snapshot = await conversationSnapshot(id);
      if (current()) setRead({ id, runId: snapshot.active_run_id, failure: null });
    } catch (error: unknown) {
      if (current())
        setRead((held) => ({
          id,
          runId: held?.id === id ? held.runId : null,
          failure: describeFailure(error),
        }));
    }
  });
  const runId = read?.id === conversationId ? read.runId : null;
  // The run’s own notices end the offer when its turn settles.
  useEffect(
    () => (runId === null ? undefined : cache.subscribe(entityKeys.run(runId), refresh)),
    [cache, runId, refresh],
  );
  return {
    runId,
    failure: read?.id === conversationId ? read.failure : null,
    refresh,
  };
}
