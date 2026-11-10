import { useState } from "react";
import { InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { QuestionForm } from "./QuestionForm";
import { useQuestionSessions } from "./QuestionSessions";
import { AppViewApprovals } from "./AppViewApproval";

/** Shared answers for the origin run, including a One session worker's questions. */
export function RunQuestions({ run }: { run: AgentRun | null }) {
  const { sessions, failure } = useQuestionSessions(run);
  const [stopping, setStopping] = useState(false);
  const [stopFailure, setStopFailure] = useState<string | null>(null);
  const stop = async () => {
    if (run === null) return;
    setStopping(true);
    setStopFailure(null);
    try {
      await stopAgent(run.run_id);
    } catch (error: unknown) {
      setStopFailure(describeFailure(error));
    } finally {
      setStopping(false);
    }
  };
  return (
    <>
      {failure !== null && (
        <InlineNotice density="compact" title="Couldn’t read questions">
          {failure}
        </InlineNotice>
      )}
      {stopFailure !== null && (
        <InlineNotice density="compact" title="Couldn’t stop the run">
          {stopFailure}
        </InlineNotice>
      )}
      {sessions.map((session) => (
        <QuestionForm
          key={session.key}
          session={session}
          stopDisabled={stopping}
          onStop={() => {
            void stop();
          }}
        />
      ))}
      <AppViewApprovals run={run} />
    </>
  );
}
