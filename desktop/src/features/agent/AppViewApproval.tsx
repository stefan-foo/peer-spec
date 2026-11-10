import { useId, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { Button, Icon, InlineNotice, MenuButton } from "../../components";
import type { AgentRun, AppViewDecision, PendingAppView } from "../../generated/bindings";
import { answerAppViewPermission, pendingAppViews } from "../../ipc/appViews";
import { describeFailure } from "../../ipc/host";
import { isActiveStatus } from "./runPresentation";

import "./agent.css";

const requestKey = () => entityKeys.appViews;

/** Follow optional host capture approvals. Omit the run to follow all, or pass null to stop.
 * These requests arrive independently of provider questions.
 */
export function useAppViewApprovals(runId?: string | null) {
  const scope = runId === undefined ? "all" : runId;
  const [read, setRead] = useState<{
    scope: string;
    requests: PendingAppView[];
    failure: string | null;
  } | null>(null);
  const refresh = useCoalescedRead(scope, requestKey, async (id, isCurrent) => {
    try {
      const requests = await pendingAppViews();
      if (isCurrent()) {
        setRead({
          scope: id,
          requests: requests.filter(
            (request) => request.state === "AwaitingApproval" && (id === "all" || request.run_id === id),
          ),
          failure: null,
        });
      }
    } catch (error: unknown) {
      if (isCurrent()) setRead({ scope: id, requests: [], failure: describeFailure(error) });
    }
  });
  return read?.scope === scope ? { ...read, refresh } : { requests: [], failure: null, refresh };
}

/** Show the current run's screenshot approvals alongside its other requests. */
export function AppViewApprovals({ run }: { run: AgentRun | null }) {
  const runId = run !== null && isActiveStatus(run.status) ? run.run_id : null;
  const { requests, failure, refresh } = useAppViewApprovals(runId);
  return (
    <>
      {failure !== null && (
        <InlineNotice density="compact" title="Couldn’t read screenshot requests">
          {failure}
        </InlineNotice>
      )}
      {requests.map((request) => (
        <AppViewApproval key={request.request_id} request={request} onDecided={refresh} />
      ))}
    </>
  );
}

/** The decision applies to the main app window, including every visible pane. */
export function AppViewApproval({
  request,
  onDecided,
  showConversation = false,
}: {
  request: PendingAppView;
  onDecided: () => void;
  showConversation?: boolean;
}) {
  const titleId = useId();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const decide = async (decision: AppViewDecision) => {
    if (busy) return;
    setBusy(true);
    setFailure(null);
    try {
      await answerAppViewPermission(request.request_id, decision);
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setBusy(false);
      onDecided();
    }
  };
  return (
    <section className="agent-question agent-approval app-view-approval" aria-labelledby={titleId}>
      <h3 className="agent-question-title" id={titleId}>
        Allow a picture of Peer Spec?
      </h3>
      <div className="agent-approval-body">
        {showConversation && (
          <p className="agent-approval-detail">
            Chat <strong>{request.conversation_title}</strong>
          </p>
        )}
        <p className="agent-approval-detail">
          The main Peer Spec window, including its visible sidebar and discussions.
        </p>
        {request.reason !== null && <p className="agent-approval-detail">{request.reason}</p>}
      </div>
      <div className="agent-question-footer">
        <span className="agent-question-spacer" />
        <Button
          size="small"
          disabled={busy}
          onClick={() => {
            void decide("Deny");
          }}
        >
          Deny
        </Button>
        <span className="agent-approval-allow">
          <Button
            size="small"
            variant="prominent"
            disabled={busy}
            onClick={() => {
              void decide("AllowOnce");
            }}
          >
            Allow
          </Button>
          {request.can_allow_for_chat && (
            <MenuButton
              label="More screenshot options"
              icon={<Icon name="menu" size={12} />}
              variant="prominent"
              size="small"
              disabled={busy}
              open={menuOpen}
              onOpenChange={setMenuOpen}
              actions={[
                {
                  label: "Allow for this chat",
                  description: "Also allows later pictures of the main Peer Spec window in this chat.",
                  onSelect: () => {
                    void decide("AllowForChat");
                  },
                },
              ]}
            />
          )}
        </span>
      </div>
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </section>
  );
}
