import { type ReactElement, useId, useSyncExternalStore } from "react";

import { Button, InlineNotice } from "../../components";
import type { AgentApprovalRequest, AgentQuestion } from "../../generated/bindings";
import type { QuestionSession } from "./questionSession";

/** The label of the option that lets the agent go ahead (`agent::approvals`); it is the prominent one. */
const allow = "Allow";

/**
 * The card for a provider's request to do something outside the turn's rules: the core's question,
 * what the action would do in the provider's own words, and one button per offered option, the
 * allowing one prominent and last. Choosing sends the answer at once through the request's question
 * session, so the session's failure handling (a stale revision, a request that is no longer live)
 * shows here as the form's does. Stop on the run denies an open approval.
 */
export function ApprovalCard({
  session,
  question,
  approval,
}: {
  session: QuestionSession;
  /** The request's one question: its text is the title and its options are the answers. */
  question: AgentQuestion;
  approval: AgentApprovalRequest;
}): ReactElement {
  const state = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const titleId = useId();
  const busy = !state.canEdit || state.submitting;
  const hasTarget = approval.command !== null || approval.tool !== null;
  const options = [
    ...question.options.filter((option) => option.label !== allow),
    ...question.options.filter((option) => option.label === allow),
  ];
  return (
    <section className="agent-question agent-approval" aria-labelledby={titleId}>
      <h3 className="agent-question-title" id={titleId}>
        {question.question}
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
        {options.map((option) => (
          <Button
            key={option.label}
            size="small"
            variant={option.label === allow ? "prominent" : "bordered"}
            disabled={busy}
            onClick={() => {
              void session.decide(option.label);
            }}
          >
            {option.label}
          </Button>
        ))}
      </div>
      {state.failure !== null && <InlineNotice>{state.failure}</InlineNotice>}
    </section>
  );
}
