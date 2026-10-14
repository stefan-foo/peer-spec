import { useEffect, useState } from "react";
import { Icon, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import { isActiveStatus } from "./runPresentation";
import { useRunWork } from "./useRunWork";
import { workLineModel } from "./workLineModel";
import "./workLine.css";

/** Live work evidence, expanded during work and folded when the provider turn settles. */
export function WorkLine({ run }: { run: AgentRun }) {
  const evidence = useRunWork(run.run_id);
  const active = isActiveStatus(run.status);
  const [disclosure, setDisclosure] = useState({ runId: run.run_id, active, open: active });
  const [now, setNow] = useState(Date.now);
  if (disclosure.runId !== run.run_id || disclosure.active !== active) {
    setDisclosure({ runId: run.run_id, active, open: active });
  }
  useEffect(() => {
    if (!active) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [active]);
  const model = workLineModel(run.status, evidence?.steps ?? null, now, run.provisional_text);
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
            {model.summary}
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
              {model.interim !== null && (
                <li data-interim="true">
                  <p className="agent-work-text">{model.interim}</p>
                </li>
              )}
            </ol>
          )}
        </details>
      )}
      {failure !== null && <InlineNotice title="Couldn’t read work steps">{failure}</InlineNotice>}
    </div>
  );
}
