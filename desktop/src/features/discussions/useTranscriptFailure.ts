import { useCallback, useMemo } from "react";

import { runAppCommand } from "../../app/appCommands";
import type {
  AgentRunStatus,
  ConversationSnapshot,
  ModelRef,
  RunFailureKind,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import type { RunFailureAction } from "../agent/runPresentation";
import type { WorkLineModel } from "../agent/workLineModel";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { useSpecificationEditing } from "../editing/useEditing";
import { useOwnerDrafts } from "./DiscussionsContext";
import type { TranscriptMarkers } from "./transcriptMarkup";

/**
 * The failed state of the discussion's own agent turn in its transcript (`working` of
 * `useTranscriptWork`): which actions its work line offers, and what each does. A failure the person
 * dismissed (the snapshot's `latest_run_failure_dismissed` for that run) leaves the transcript. A turn
 * the person stopped, or a queued request they removed, is not a failure and offers nothing.
 * Retry, Start new session and Dismiss are the discussion composer's own commands (`retryFailedRun`,
 * `startNewSession`, `dismissRunFailure`), which guard against a second request in flight and report their failures
 * above the composer. An eligible queued request offers its queue's versioned Retry. Open settings is offered only when the
 * provider is not set up (`failure_kind` `ProviderSetup`), where the settings are the remedy.
 */
export function useTranscriptFailure(
  specificationId: string | null,
  conversationId: string | null,
  working: {
    runId: string;
    status: AgentRunStatus;
    model?: ModelRef | null;
    contextRefused: boolean;
    failureKind: RunFailureKind | null;
    work: WorkLineModel;
  } | null,
  snapshot: ConversationSnapshot | null,
  onFailure: (message: string) => void,
): { working: TranscriptMarkers["working"]; act: (runId: string, action: RunFailureAction) => void } {
  const { replyDraft } = useOwnerDrafts();
  const registry = useComposerRegistry();
  const editing = useSpecificationEditing(specificationId);
  const job = editing.activity?.jobs.find((entry) => entry.job_id === working?.runId);
  const dismissed =
    working !== null && snapshot?.latest_run_id === working.runId && snapshot.latest_run_failure_dismissed;
  // What the two agents do by themselves is not retried.
  const failedRun = snapshot?.companion.failed_run ?? null;
  const unasked = failedRun !== null && failedRun.run_id === working?.runId && !failedRun.can_retry;
  const shown = useMemo((): TranscriptMarkers["working"] => {
    if (working === null || working.work.failure === null) return working;
    if (dismissed) return null;
    const actions: RunFailureAction[] = [];
    if (working.contextRefused) actions.push("newSession");
    else if (!unasked && ((job === undefined && working.status === "Failed") || job?.can_retry))
      actions.push("retry");
    if (working.failureKind === "ProviderSetup") actions.push("openSettings");
    if (!job?.can_retry) actions.push("dismiss");
    return { runId: working.runId, model: working.model, work: working.work, actions };
  }, [working, dismissed, unasked, job]);
  const act = useCallback(
    (runId: string, action: RunFailureAction) => {
      if (conversationId === null || shown?.runId !== runId || !shown.actions?.includes(action)) return;
      if (action === "openSettings") {
        runAppCommand("open_settings");
        return;
      }
      const queue = editing.actions;
      if (action === "retry" && job?.can_retry && queue !== null) {
        void queue.retry(job).then((retried) => {
          const failure = queue.getSnapshot().commandFailure;
          if (!retried && failure !== null) onFailure(failure);
        });
        return;
      }
      replyDraft(conversationId).then(
        (draft) => {
          const session = registry.session(draft);
          if (action === "retry") void session.retryFailedRun(runId);
          else if (action === "newSession") void session.startNewSession(runId, conversationId);
          else void session.dismissRunFailure(runId);
        },
        (error: unknown) => {
          onFailure(`The discussion’s composer could not be opened: ${describeFailure(error)}`);
        },
      );
    },
    [conversationId, shown, job, editing.actions, replyDraft, registry, onFailure],
  );
  return { working: shown, act };
}
