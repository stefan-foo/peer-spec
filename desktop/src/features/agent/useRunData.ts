import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  AgentActionIntent,
  AgentRun,
  AgentRunInput,
  AgentRunStatus,
  ProposalSummary,
  RunContainmentView,
} from "../../generated/bindings";
import {
  agentAction,
  agentRun,
  agentRunContainment,
  agentRunInput,
  agentRunProposal,
} from "../../ipc/agentRuns";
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

/**
 * What a run's agent received for its turn (`agent_run_input`), read again when the run's status
 * changes (the record is written as the turn is sent) and kept meanwhile. `null` while the run has
 * not been read and for a run without a record, which is not a failure.
 */
export function useRunInput(
  runId: string,
  status: AgentRunStatus,
): { input: AgentRunInput | null; failure: string | null } {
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
  }, [ready, runId, status]);
  return state?.runId === runId
    ? { input: state.input, failure: state.failure }
    : { input: null, failure: null };
}
