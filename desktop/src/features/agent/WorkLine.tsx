import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { runAppCommand } from "../../app/appCommands";
import { Button, Icon, InlineNotice } from "../../components";
import { pluralize } from "../../components/pluralize";
import type { AgentRun, AgentRunStatus, RunWorkStep } from "../../generated/bindings";
import { isActiveStatus } from "./runPresentation";
import { useRunWork } from "./useRunWork";
import { type SubagentModel, type WorkStepModel, workLineModel } from "./workLineModel";
import "./workLine.css";

/**
 * Live work evidence, expanded during work and folded when the provider turn settles. The agent's
 * interim message of a running turn stays visible below the steps, folded or not, and before the
 * steps are read. Only the summary's clock re-renders every second.
 *
 * A failed or interrupted run that ended with an error is the line's failed state: it opens on its own, with the provider's
 * reason as its last row, and Open settings under it when the provider is not set up. (A discussion's own turn shows its failed state,
 * with Retry and Dismiss, in the transcript.)
 */
export function WorkLine({ run }: { run: AgentRun }) {
  const evidence = useRunWork(run.run_id);
  // The step list never reads the clock; the summary keeps its own (`WorkSummary`).
  const [readAt] = useState(Date.now);
  const steps = evidence?.steps ?? null;
  const model = workLineModel(run.status, steps, readAt, run.provisional_text, run.error);
  const { active, open } = model;
  const [disclosure, setDisclosure] = useState({ runId: run.run_id, active, initial: open, open });
  if (disclosure.runId !== run.run_id || disclosure.active !== active || disclosure.initial !== open) {
    setDisclosure({ runId: run.run_id, active, initial: open, open });
  }
  const failure = evidence?.failure ?? null;
  if (!model.visible && failure === null) return null;
  return (
    <div
      className="agent-work-line"
      data-active={model.active || undefined}
      data-failed={model.failure !== null || undefined}
    >
      {model.visible && (
        <details
          open={disclosure.open}
          onToggle={(event) => {
            setDisclosure({ ...disclosure, open: event.currentTarget.open });
          }}
        >
          <summary title="Duration of reported work, from provider step observation times">
            <span className="agent-work-chevron" aria-hidden="true">
              <Icon name="disclosure" size={11} />
            </span>
            <WorkSummary status={run.status} steps={steps} error={run.error} />
          </summary>
          {evidence === null && model.failure === null ? (
            <p>Loading work steps…</p>
          ) : (
            <ol>
              <WorkSteps steps={model.steps} active={model.active} />
              {model.failure !== null && (
                <li className="agent-work-failure">
                  <p className="agent-work-text" role="alert">
                    {model.failure}
                  </p>
                  {run.failure_kind === "ProviderSetup" && (
                    <div className="agent-work-actions">
                      <Button
                        size="mini"
                        variant="borderless"
                        onClick={() => {
                          runAppCommand("open_settings");
                        }}
                      >
                        Open settings
                      </Button>
                    </div>
                  )}
                </li>
              )}
            </ol>
          )}
        </details>
      )}
      {model.interim !== null && <InterimText text={model.interim} />}
      {failure !== null && (
        <InlineNotice density="compact" title="Couldn’t read work steps">
          {failure}
        </InlineNotice>
      )}
    </div>
  );
}

function WorkSteps({ steps, active }: { steps: readonly WorkStepModel[]; active: boolean }) {
  return steps.map((step, index) => {
    const thought = step.kind === "ReasoningSummary";
    const commentary = step.kind === "Commentary";
    return (
      <li
        key={step.id === null ? `position-${String(index)}` : `step-${step.id}`}
        data-thought={thought || undefined}
        data-commentary={commentary || undefined}
        data-live={step.live || undefined}
      >
        {step.subagent !== null ? (
          <SubagentRow name={step.label} subagent={step.subagent} />
        ) : thought || commentary ? (
          <p className="agent-work-text">{step.detail ?? step.label}</p>
        ) : step.kind === "Command" || step.detail !== null ? (
          <details className="agent-work-response agent-work-tool">
            <summary>
              {step.kind === "Command" ? (
                <span>{step.verb}</span>
              ) : (
                <>
                  <span className="agent-work-verb">{step.verb}</span>
                  <code>{step.label}</code>
                </>
              )}
              {step.completion !== null && !(step.kind === "Command" && active) && (
                <small>{step.completion}</small>
              )}
            </summary>
            <pre>
              {step.kind === "Command"
                ? `${step.label}${step.detail === null ? "" : `\n\n${step.detail}`}`
                : step.detail}
            </pre>
          </details>
        ) : (
          <>
            <span className="agent-work-verb">{step.verb}</span>
            <code title={step.label}>{step.label}</code>
            {step.completion !== null && <small>{step.completion}</small>}
          </>
        )}
        {(thought || commentary) && step.completion !== null && <small>{step.completion}</small>}
        {step.subagents !== null && (
          <div className="agent-work-subagents" aria-label="Subagents">
            {step.subagents.map((agent) => (
              <div className="agent-work-subagent" key={agent.threadId}>
                <span>Subagent</span>
                <code>{agent.threadId}</code>
                <small>{agent.status}</small>
              </div>
            ))}
          </div>
        )}
      </li>
    );
  });
}

/** A subagent's name, what it does now or how it ended, and its time, with its own steps folded. */
function SubagentRow({ name, subagent }: { name: string; subagent: SubagentModel }) {
  return (
    <details className="agent-work-response agent-work-tool agent-work-agent" data-state={subagent.state}>
      <summary>
        <span className="agent-work-agent-name">{name}</span>
        <span className="agent-work-agent-now">{subagent.now}</span>
        <small>{subagent.duration}</small>
      </summary>
      <ol>
        {subagent.omitted > 0 && (
          <li>
            <small>{pluralize(subagent.omitted, "earlier step", "earlier steps")} not kept</small>
          </li>
        )}
        <WorkSteps steps={subagent.steps} active={subagent.state === "running"} />
      </ol>
    </details>
  );
}

/**
 * The interim message as a quiet scroll box of bounded height that follows the end of the text
 * while the reader has not scrolled up, like the provisional answer.
 */
function InterimText({ text }: { text: string }) {
  const box = useRef<HTMLParagraphElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    const element = box.current;
    if (element !== null && following.current) element.scrollTop = element.scrollHeight;
  }, [text]);
  return (
    <p
      ref={box}
      className="agent-work-text agent-work-interim"
      role="region"
      aria-label="Agent interim message"
      tabIndex={0}
      onScroll={(event) => {
        const element = event.currentTarget;
        // Within a line of the end counts as following it.
        following.current = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
      }}
    >
      {text}
    </p>
  );
}

/** The work line's summary ("Working · 0:42"), ticking once a second while the run is active. */
function WorkSummary({
  status,
  steps,
  error,
}: {
  status: AgentRunStatus;
  steps: readonly RunWorkStep[] | null;
  error: string | null;
}) {
  const active = isActiveStatus(status);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!active) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [active]);
  return <>{workLineModel(status, steps, now, "", error).summary}</>;
}
