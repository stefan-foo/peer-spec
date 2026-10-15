import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon, InlineNotice } from "../../components";
import type { AgentRun, AgentRunStatus, RunWorkStep } from "../../generated/bindings";
import { isActiveStatus } from "./runPresentation";
import { useRunWork } from "./useRunWork";
import { workLineModel } from "./workLineModel";
import "./workLine.css";

/**
 * Live work evidence, expanded during work and folded when the provider turn settles. The agent's
 * interim message of a running turn stays visible below the steps, folded or not, and before the
 * steps are read. Only the summary's clock re-renders every second.
 */
export function WorkLine({ run }: { run: AgentRun }) {
  const evidence = useRunWork(run.run_id);
  const active = isActiveStatus(run.status);
  const [disclosure, setDisclosure] = useState({ runId: run.run_id, active, open: active });
  // The step list never reads the clock; the summary keeps its own (`WorkSummary`).
  const [readAt] = useState(Date.now);
  if (disclosure.runId !== run.run_id || disclosure.active !== active) {
    setDisclosure({ runId: run.run_id, active, open: active });
  }
  const steps = evidence?.steps ?? null;
  const model = workLineModel(run.status, steps, readAt, run.provisional_text);
  const failure = evidence?.failure ?? null;
  if (!model.visible && failure === null) return null;
  return (
    <div className="agent-work-line" data-active={model.active || undefined}>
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
            <WorkSummary status={run.status} steps={steps} />
          </summary>
          {evidence === null ? (
            <p>Loading work steps…</p>
          ) : (
            <ol>
              {model.steps.map((step, index) => {
                const thought = step.kind === "ReasoningSummary";
                return (
                  <li key={index} data-thought={thought || undefined} data-live={step.live || undefined}>
                    {thought ? (
                      <p className="agent-work-text">{step.detail ?? step.label}</p>
                    ) : (
                      <>
                        <span className="agent-work-verb">{step.verb}</span>
                        <code title={step.label}>{step.label}</code>
                      </>
                    )}
                    {step.completion !== null && <small>{step.completion}</small>}
                    {!thought && step.detail !== null && (
                      <details className="agent-work-response">
                        <summary>{step.kind === "Command" ? "Command details" : "Details"}</summary>
                        <pre>{step.detail}</pre>
                      </details>
                    )}
                  </li>
                );
              })}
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
function WorkSummary({ status, steps }: { status: AgentRunStatus; steps: readonly RunWorkStep[] | null }) {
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
  return <>{workLineModel(status, steps, now).summary}</>;
}
