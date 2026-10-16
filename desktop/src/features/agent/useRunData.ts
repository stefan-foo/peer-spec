import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { AgentRun, AgentRunInput } from "../../generated/bindings";
import { agentRun, agentRunInput } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";

/** A run read from the core, and why reading it failed. */
export interface RunRead {
  /** The run `runId` as last read; kept while it is read again or the read fails. */
  run: AgentRun | null;
  failure: string | null;
}

/**
 * Follows one run: reads its snapshot (`agent_run`) and reads it again whenever the change feed
 * announces a change to it (`RunChanged`, which also covers the streamed provisional text and the
 * live question). Reads are coalesced (`useCoalescedRead`), so a burst of streamed text is not one
 * read per notice.
 */
export function useAgentRun(runId: string | null): RunRead {
  const [state, setState] = useState<{ runId: string; run: AgentRun | null; failure: string | null } | null>(
    null,
  );
  useCoalescedRead(runId, entityKeys.run, async (id, isCurrent) => {
    try {
      const run = await agentRun(id);
      if (isCurrent()) setState({ runId: id, run, failure: null });
    } catch (error: unknown) {
      if (isCurrent()) {
        setState((previous) => ({
          runId: id,
          run: previous?.runId === id ? previous.run : null,
          failure: describeFailure(error),
        }));
      }
    }
  });

  if (runId === null || state?.runId !== runId) return { run: null, failure: null };
  return { run: state.run, failure: state.failure };
}

/** Reads a run's immutable input only when its instructions are opened; starts no agent. */
export function useRunInput(runId: string): {
  input: AgentRunInput | null;
  failure: string | null;
  loaded: boolean;
} {
  const { ready } = useWorkbenchData();
  const [state, setState] = useState<{
    runId: string;
    input: AgentRunInput | null;
    failure: string | null;
  } | null>(null);
  useEffect(() => {
    if (!ready) return;
    let current = true;
    agentRunInput(runId).then(
      (input) => {
        if (current) setState({ runId, input, failure: null });
      },
      (error: unknown) => {
        if (current) setState({ runId, input: null, failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [ready, runId]);
  return state?.runId === runId
    ? { input: state.input, failure: state.failure, loaded: true }
    : { input: null, failure: null, loaded: false };
}
