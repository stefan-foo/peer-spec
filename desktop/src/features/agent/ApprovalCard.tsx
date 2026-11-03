import { type ReactElement, useId, useState, useSyncExternalStore } from "react";

import { Button, Icon, InlineNotice, MenuButton } from "../../components";
import type { AgentApprovalRequest, AgentQuestion } from "../../generated/bindings";
import type { QuestionSession } from "./questionSession";

/** The label of the option that lets the agent go ahead (`agent::approvals`); it is the prominent one. */
const allow = "Allow";

/** The label of the option that refuses the request; it is the bordered button. */
const deny = "Deny";

/**
 * The card for a provider's request to do something outside the turn's rules: the core's question,
 * what the action would do in the provider's own words, and the answers: Deny as a bordered button
 * and Allow last as the prominent one, with a chevron menu attached to it that lists any further
 * option (such as Allow for this discussion) with its description. Choosing sends the answer at once through the request's question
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
  const [menuOpen, setMenuOpen] = useState(false);
  const denying = question.options.find((option) => option.label === deny);
  const allowing = question.options.find((option) => option.label === allow);
  const further = question.options.filter((option) => option.label !== allow && option.label !== deny);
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
        {denying !== undefined && (
          <Button
            size="small"
            disabled={busy}
            onClick={() => {
              void session.decide(denying.label);
            }}
          >
            {denying.label}
          </Button>
        )}
        <span className="agent-approval-allow">
          {allowing !== undefined && (
            <Button
              size="small"
              variant="prominent"
              disabled={busy}
              onClick={() => {
                void session.decide(allowing.label);
              }}
            >
              {allowing.label}
            </Button>
          )}
          {further.length > 0 && (
            <MenuButton
              label="More approval options"
              icon={<Icon name="menu" size={12} />}
              variant="prominent"
              size="small"
              disabled={busy}
              open={menuOpen}
              onOpenChange={setMenuOpen}
              actions={further.map((option) => ({
                label: option.label,
                description: option.description,
                onSelect: () => {
                  void session.decide(option.label);
                },
              }))}
            />
          )}
        </span>
      </div>
      {state.failure !== null && <InlineNotice>{state.failure}</InlineNotice>}
    </section>
  );
}
