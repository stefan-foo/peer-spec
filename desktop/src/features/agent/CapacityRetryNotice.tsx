import { useRef, useState } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import { retryCapacityRun } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";

/** Shows the core-owned countdown; clicking only wakes the run's pending retry. */
export function CapacityRetryNotice({
  runId,
  retry,
}: {
  runId: string;
  retry: NonNullable<AgentRun["capacity_retry"]>;
}) {
  const submitting = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  async function retryNow() {
    if (submitting.current) return;
    submitting.current = true;
    setBusy(true);
    setFailure(null);
    try {
      await retryCapacityRun(runId);
    } catch (error: unknown) {
      setFailure(describeFailure(error));
      submitting.current = false;
      setBusy(false);
    }
  }

  const retrying = busy || retry.remaining_seconds === 0;
  return (
    <div className="agent-capacity-retry">
      <InlineNotice severity="information" density="compact">
        {retry.message}
      </InlineNotice>
      <div className="agent-capacity-retry-actions">
        <span role={retrying ? "status" : "timer"}>
          {retrying ? "Retrying…" : `Retrying in ${String(retry.remaining_seconds)}s`}
        </span>
        <Button size="small" variant="borderless" disabled={retrying} onClick={() => void retryNow()}>
          <Icon name="refresh" size={12} />
          Retry now
        </Button>
      </div>
      {failure !== null && <InlineNotice density="compact">{failure}</InlineNotice>}
    </div>
  );
}
