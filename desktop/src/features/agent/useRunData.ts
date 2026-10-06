import { useCallback, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  AgentActionIntent,
  AgentRun,
  AgentRunStatus,
  ProposalSummary,
  RunContainmentView,
} from "../../generated/bindings";
import { agentAction, agentRun, agentRunContainment, agentRunProposal } from "../../ipc/agentRuns";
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
 * live question). Reads are coalesced: notices arriving during a read cause one more read, so
 * reads never overtake each other and a burst of streamed text is not one read per notice.
 */
export function useAgentRun(runId: string | null): RunRead {
  const { cache, ready } = useWorkbenchData();
  const [state, setState] = useState<{ runId: string; run: AgentRun | null; failure: string | null } | null>(
    null,
  );
  // The run being followed, and the read in flight: a notice during a read makes it read once more.
  const target = useRef<string | null>(null);
  const flight = useRef<{ again: boolean } | null>(null);

  const read = useCallback(async () => {
    if (flight.current !== null) {
      flight.current.again = true;
      return;
    }
    const mine = { again: false };
    const noticeArrived = (): boolean => mine.again;
    flight.current = mine;
    try {
      for (;;) {
        mine.again = false;
        const id = target.current;
        if (id === null) break;
        try {
          const run = await agentRun(id);
          if (target.current === id) setState({ runId: id, run, failure: null });
        } catch (error: unknown) {
          if (target.current === id) {
            setState((previous) => ({
              runId: id,
              run: previous?.runId === id ? previous.run : null,
              failure: describeFailure(error),
            }));
          }
        }
        // A notice that arrived during the read set `again` meanwhile.
        if (!noticeArrived()) break;
      }
    } finally {
      flight.current = null;
    }
  }, []);

  useEffect(() => {
    target.current = runId;
    if (!ready || runId === null) return;
    void read();
    const unsubscribe = cache.subscribe(entityKeys.run(runId), () => {
      void read();
    });
    return () => {
      unsubscribe();
      target.current = null;
    };
  }, [cache, ready, runId, read]);

  if (runId === null || state?.runId !== runId) return { run: null, failure: null };
  return { run: state.run, failure: state.failure };
}

/**
 * What contained a run's provider session and the core's weakest label, read when the run's status
 * changes (the record is written when the session opens). `null` before it opened, and while the
 * run is not known.
 */
export function useRunContainment(
  runId: string | null,
  status: AgentRunStatus | null,
): { containment: RunContainmentView | null; failure: string | null } {
  const { ready } = useWorkbenchData();
  const [state, setState] = useState<{
    key: string;
    containment: RunContainmentView | null;
    failure: string | null;
  } | null>(null);
  const key = runId === null || status === null ? null : `${runId}/${status}`;
  useEffect(() => {
    if (!ready || runId === null || key === null) return;
    let current = true;
    agentRunContainment(runId).then(
      (containment) => {
        if (current) setState({ key, containment, failure: null });
      },
      (error: unknown) => {
        if (current) setState({ key, containment: null, failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [ready, runId, key]);
  if (key === null || state?.key !== key) return { containment: null, failure: null };
  return { containment: state.containment, failure: state.failure };
}

/** What a finished run published: the action it was admitted for and its suggestion, if any. */
export interface RunOutcome {
  intent: AgentActionIntent;
  proposal: ProposalSummary | null;
}

/**
 * The outcome of a run that ended in Completed, read once when it did (`agent_action`, and for a
 * Request edit `agent_run_proposal`). Reading never starts an agent.
 */
export function useRunOutcome(
  runId: string | null,
  status: AgentRunStatus | null,
): { outcome: RunOutcome | null; failure: string | null } {
  const { ready } = useWorkbenchData();
  const [state, setState] = useState<{
    runId: string;
    outcome: RunOutcome | null;
    failure: string | null;
  } | null>(null);
  const completed = status === "Completed";
  useEffect(() => {
    if (!ready || runId === null || !completed) return;
    let current = true;
    const read = async (): Promise<RunOutcome> => {
      const action = await agentAction(runId);
      const proposal = action.intent === "RequestEdit" ? await agentRunProposal(runId) : null;
      return { intent: action.intent, proposal };
    };
    read().then(
      (outcome) => {
        if (current) setState({ runId, outcome, failure: null });
      },
      (error: unknown) => {
        if (current) setState({ runId, outcome: null, failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [ready, runId, completed]);
  if (runId === null || !completed || state?.runId !== runId) return { outcome: null, failure: null };
  return { outcome: state.outcome, failure: state.failure };
}
