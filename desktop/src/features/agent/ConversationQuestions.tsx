import { useState } from "react";
import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { InlineNotice } from "../../components";
import { conversationSnapshot } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { useSpecificationEditing } from "../editing/useEditing";
import { isActiveStatus } from "./runPresentation";
import { RunQuestions } from "./RunQuestions";
import { useAgentRun } from "./useRunData";

/** Home and Agent work answer the same retained question session as the origin thread. */
export function ConversationQuestions({
  conversationId,
  specificationId,
}: {
  conversationId: string;
  specificationId: string | null;
}) {
  const editing = useSpecificationEditing(specificationId);
  const [read, setRead] = useState<{ id: string; runId: string | null; failure: string | null } | null>(null);
  useCoalescedRead(conversationId, entityKeys.conversation, async (id, current) => {
    try {
      const snapshot = await conversationSnapshot(id);
      if (current()) setRead({ id, runId: snapshot.active_run_id, failure: null });
    } catch (error: unknown) {
      if (current()) setRead({ id, runId: null, failure: describeFailure(error) });
    }
  });
  const worker = editing.activity?.jobs.find(
    (job) =>
      job.conversation_id === conversationId && job.mode === "SingleWorker" && isActiveStatus(job.run.status),
  );
  const { run, failure } = useAgentRun(
    worker?.run.run_id ?? (read?.id === conversationId ? read.runId : null),
  );
  return (
    <div className="agent-inbox-questions">
      {read?.id === conversationId && read.failure !== null && <InlineNotice>{read.failure}</InlineNotice>}
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      <RunQuestions run={run} />
    </div>
  );
}
