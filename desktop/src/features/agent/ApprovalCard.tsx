import { type ReactElement, useId, useSyncExternalStore } from "react";

import { Button, InlineNotice } from "../../components";
import type { AgentApprovalRequest } from "../../generated/bindings";
import type { QuestionSession } from "./questionSession";
import { approvalTitle } from "./runPresentation";

/** The two answers the core offers every approval request (`agent::approvals`). */
const allow = "Allow";
const deny = "Deny";

/**
 * The card for a provider's request to do something outside the turn's rules: what it would do, in
 * the provider's own words, and Deny and Allow. Choosing sends the answer at once through the
 * request's question session, so the session's failure handling (a stale revision, a request that is
 * no longer live) shows here as the form's does. Stop on the run denies an open approval.
 */
export function ApprovalCard({
  session,
  approval,
}: {
  session: QuestionSession;
  approval: AgentApprovalRequest;
}): ReactElement {
  const state = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const titleId = useId();
  const busy = !state.canEdit || state.submitting;
  const hasTarget = approval.command !== null || approval.tool !== null;
  return (
    <section className="agent-question agent-approval" aria-labelledby={titleId}>
      <h3 className="agent-question-title" id={titleId}>
        {approvalTitle(approval)}
      </h3>
      <div className="agent-approval-body">
        {approval.command !== null && <pre className="agent-approval-code">{approval.command}</pre>}
        {approval.command === null && approval.tool !== null && (
          <p className="agent-approval-tool">{approval.tool}</p>
        )}
        {approval.input !== null && <pre className="agent-approval-code">{approval.input}</pre>}
        {approval.network_host !== null && (
          <p className="agent-approval-detail">
            {hasTarget ? "Network: " : ""}
            <span className="agent-approval-value">{approval.network_host}</span>
          </p>
        )}
        {approval.cwd !== null && (
          <p className="agent-approval-detail">
            In <span className="agent-approval-value">{approval.cwd}</span>
          </p>
        )}
        {approval.paths.length > 0 && (
          <ul className="agent-approval-paths">
            {approval.paths.map((path) => (
              <li key={path} className="agent-approval-value">
                {path}
              </li>
            ))}
          </ul>
        )}
        {approval.reason !== null && <p className="agent-approval-detail">{approval.reason}</p>}
      </div>
      <div className="agent-question-footer">
        <span className="agent-question-spacer" />
        <Button
          size="small"
          disabled={busy}
          onClick={() => {
            void session.decide(deny);
          }}
        >
          {deny}
        </Button>
        <Button
          size="small"
          variant="prominent"
          disabled={busy}
          onClick={() => {
            void session.decide(allow);
          }}
        >
          {allow}
        </Button>
      </div>
      {state.failure !== null && <InlineNotice>{state.failure}</InlineNotice>}
    </section>
  );
}
