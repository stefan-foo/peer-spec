import { useState } from "react";
import { Button, InlineNotice } from "../../components";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { RunInput } from "./RunInput";
import { RunQuestions } from "./RunQuestions";
import { isActiveStatus, statusLabel } from "./runPresentation";
import { useAgentRun } from "./useRunData";
import { WorkLine } from "./WorkLine";
import { WorkspaceResult } from "./WorkspaceResult";
import { RunFailure } from "./RunFailure";

/** One session's origin composer follows its worker run, whose own RunChanged notices carry questions. */
export function WorkerRunArea({ runId }: { runId: string }) {
  const { run, failure } = useAgentRun(runId);
  const [stopping, setStopping] = useState(false);
  const [stopFailure, setStopFailure] = useState<string | null>(null);
  const stop = async () => {
    setStopping(true);
    setStopFailure(null);
    try {
      await stopAgent(runId);
    } catch (error: unknown) {
      setStopFailure(describeFailure(error));
    } finally {
      setStopping(false);
    }
  };
  return (
    <div className="agent-run-area">
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      {stopFailure !== null && <InlineNotice>{stopFailure}</InlineNotice>}
      {run !== null && (
        <>
          {/* The run's line also holds "Instructions sent", which opens below it. */}
          <RunInput run={run}>
            {(instructions) =>
              (isActiveStatus(run.status) || instructions !== null) && (
                <div className="agent-run-line" data-active={isActiveStatus(run.status) || undefined}>
                  {isActiveStatus(run.status) && <span role="status">{statusLabel(run.status)}</span>}
                  <span className="agent-run-spacer" />
                  {instructions}
                </div>
              )
            }
          </RunInput>
          <WorkLine run={run} />
          <WorkspaceResult run={run} />
          {/* While the turn runs the work line carries the interim text as its newest row. */}
          {!isActiveStatus(run.status) && run.provisional_text !== "" && run.status !== "Completed" && (
            <p className="agent-provisional-text">{run.provisional_text}</p>
          )}
          <RunFailure run={run} />
          {isActiveStatus(run.status) && (
            <Button
              size="small"
              disabled={stopping}
              onClick={() => {
                void stop();
              }}
            >
              Stop agent
            </Button>
          )}
          <RunQuestions run={run} />
        </>
      )}
    </div>
  );
}
