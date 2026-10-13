import { useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { ContextUsage } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { contextUsage } from "../../ipc/usage";

/** What the context meter holds for one discussion. */
export interface ContextUsageState {
  /** The core's latest reading; `null` before the first read and after a failed one. */
  usage: ContextUsage | null;
  /** Why the reading could not be read; `null` when it could. */
  failure: string | null;
}

/**
 * Follows the discussion's context usage (SPEC-012 D9). The reading is stored in the reporting
 * run's snapshot, so it is read again whenever the change feed announces the discussion or one of
 * the runs that can report for it: `runIds` are the discussion's own runs, or in One session the
 * session's, and the run of the reading held is always watched. Reading starts nothing and
 * writes nothing; reads are coalesced like every followed entity.
 */
export function useContextUsage(conversationId: string | null, runIds: readonly string[]): ContextUsageState {
  const { cache } = useWorkbenchData();
  const [state, setState] = useState<{
    id: string;
    usage: ContextUsage | null;
    failure: string | null;
  } | null>(null);
  const request = useCoalescedRead(conversationId, entityKeys.conversation, async (id, current) => {
    try {
      const usage = await contextUsage(id);
      if (current()) setState({ id, usage, failure: null });
    } catch (error: unknown) {
      if (current()) setState({ id, usage: null, failure: describeFailure(error) });
    }
  });

  const held = state?.id === conversationId ? state.usage : null;
  const reportingRun = held !== null && typeof held.state === "object" ? held.state.Reported.run_id : null;
  const watched = [...new Set([...runIds, ...(reportingRun === null ? [] : [reportingRun])])]
    .sort()
    .join(",");
  useEffect(() => {
    if (watched === "") return;
    const stops = watched.split(",").map((runId) => cache.subscribe(entityKeys.run(runId), request));
    return () => {
      for (const stop of stops) stop();
    };
  }, [cache, watched, request]);

  // A different set of runs (a new turn started) can have reported since the last read.
  const runKey = runIds.join(",");
  const previousRuns = useRef<string | null>(null);
  useEffect(() => {
    if (previousRuns.current !== null && previousRuns.current !== runKey) request();
    previousRuns.current = runKey;
  }, [runKey, request]);

  return state?.id === conversationId
    ? { usage: state.usage, failure: state.failure }
    : { usage: null, failure: null };
}
