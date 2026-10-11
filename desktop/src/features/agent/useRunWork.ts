import { useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import type { AgentRun, RunWorkStep } from "../../generated/bindings";
import { runWorkSteps } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";

/** Evidence followed on the same RunChanged notices as the run snapshot. */
export function useRunWork(run: AgentRun | null) {
  const id = run?.run_id ?? null;
  const [state, setState] = useState<{
    id: string;
    steps: RunWorkStep[] | null;
    failure: string | null;
  } | null>(null);
  useCoalescedRead(id, entityKeys.run, async (runId, current) => {
    try {
      const steps = await runWorkSteps(runId);
      if (current()) setState({ id: runId, steps, failure: null });
    } catch (error: unknown) {
      if (current()) setState({ id: runId, steps: null, failure: describeFailure(error) });
    }
  });
  return state?.id === id ? state : null;
}
