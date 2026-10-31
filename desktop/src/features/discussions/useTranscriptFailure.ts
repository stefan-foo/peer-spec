import { useCallback, useMemo } from "react";

import { runAppCommand } from "../../app/appCommands";
import type { ConversationSnapshot, RunFailureKind } from "../../generated/bindings";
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
 * above the composer. A queued request offers no Retry here: the core runs it again and resumes its queue on
 * Dismiss (and on Start new session, after the new context). Open settings is offered only when the
 * provider is not set up (`failure_kind` `ProviderSetup`), where the settings are the remedy.
 */
export function useTranscriptFailure(
  specificationId: string | null,
  conversationId: string | null,
  working: {
    runId: string;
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
  const queued =
    working !== null && editing.activity?.jobs.some((job) => job.job_id === working.runId) === true;
  const dismissed =
    working !== null && snapshot?.latest_run_id === working.runId && snapshot.latest_run_failure_dismissed;
  const shown = useMemo((): TranscriptMarkers["working"] => {
    if (working === null || working.work.failure === null) return working;
    if (dismissed) return null;
    const actions: RunFailureAction[] = [];
    if (working.contextRefused) actions.push("newSession");
    else if (!queued) actions.push("retry");
    if (working.failureKind === "ProviderSetup") actions.push("openSettings");
    actions.push("dismiss");
    return { runId: working.runId, work: working.work, actions };
  }, [working, dismissed, queued]);
  const act = useCallback(
    (runId: string, action: RunFailureAction) => {
      if (action === "openSettings") {
        runAppCommand("open_settings");
        return;
      }
      // Only the failure the transcript shows, of this discussion.
      if (conversationId === null || shown?.runId !== runId || shown.work.failure === null) return;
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
    [conversationId, shown, replyDraft, registry, onFailure],
  );
  return { working: shown, act };
}
