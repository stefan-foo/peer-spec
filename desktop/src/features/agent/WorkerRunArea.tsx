import { useState } from "react";
import { Button, InlineNotice } from "../../components";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { RunQuestions } from "./RunQuestions";
import { isActiveStatus } from "./runPresentation";
import { useAgentRun } from "./useRunData";
import { WorkLine } from "./WorkLine";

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
          <WorkLine run={run} />
          {run.provisional_text !== "" && run.status !== "Completed" && (
            <p className="agent-provisional-text">{run.provisional_text}</p>
          )}
          {run.error !== null && <InlineNotice>{run.error}</InlineNotice>}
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
