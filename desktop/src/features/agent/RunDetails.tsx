import type { ReactElement } from "react";

import type { AgentRun, RunContainmentView } from "../../generated/bindings";
import { ContainmentMatrix, EnforcementTag } from "./ContainmentMatrix";
import { modelAndEffort, operatingSystemLabel } from "./runPresentation";

/**
 * What one run used and what contained it (REQ-053.8, SCN-185): the model and effort, then the
 * enforcement matrix the core recorded when the provider session opened (one row per tool class
 * and property, whether the probe checked it), the integrations the provider reported, and what
 * each label means with the residual risk of the weaker ones. The record, its weakest label and
 * every row's label are the core's; this component only names them.
 */
export function RunDetails({
  run,
  containment,
  failure,
}: {
  run: AgentRun;
  containment: RunContainmentView | null;
  failure: string | null;
}): ReactElement {
  const requested = `${run.requested_model.model_id} · ${run.requested_reasoning_effort}`;
  const used = modelAndEffort(run);

  return (
    <div className="agent-run-details" role="group" aria-label="Run details">
      <p className="agent-run-details-line">
        <span className="agent-run-details-term">Model</span>
        {used}
        {used === requested ? "" : ` (requested ${requested})`}
      </p>
      {failure !== null && (
        <p className="agent-run-details-line">{`Containment could not be read: ${failure}`}</p>
      )}
      {failure === null && containment === null && (
        <p className="agent-run-details-line">
          No containment record yet. The core writes it when Codex’s session opens; a turn that was refused
          before then has none.
        </p>
      )}
      {containment !== null && (
        <>
          <p className="agent-run-details-line">
            <span className="agent-run-details-term">Weakest label</span>
            {containment.weakest_label === null ? (
              "None recorded"
            ) : (
              <EnforcementTag enforcement={containment.weakest_label} />
            )}
          </p>
          <p className="agent-run-details-caption">
            {`Verified on ${operatingSystemLabel(containment.operating_system)} before the session opened (policy version ${String(containment.policy_version)}, probe version ${String(containment.probe_version)}).`}
          </p>
          <ContainmentMatrix containment={containment} />
        </>
      )}
    </div>
  );
}
