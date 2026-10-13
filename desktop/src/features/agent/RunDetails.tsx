import type { ReactElement } from "react";

import type { AgentRun, RunContainmentView } from "../../generated/bindings";
import { ContainmentMatrix, EnforcementTag } from "./ContainmentMatrix";
import {
  enforcementLabel,
  enforcementMeaning,
  integrationLabel,
  integrationStateLabel,
  modelAndEffort,
  operatingSystemLabel,
  propertyLabel,
  residualRiskText,
  toolClassLabel,
} from "./runPresentation";

/** Passive tooltip text of the run's own historical containment record, never the current settings. */
export function runDetailsText(
  run: AgentRun,
  containment: RunContainmentView | null,
  failure: string | null,
): string {
  const requested = `${run.requested_model.model_id} · ${run.requested_reasoning_effort}`;
  const used = modelAndEffort(run);
  const lines = [`Model: ${used}${used === requested ? "" : ` (requested ${requested})`}`];
  if (failure !== null) lines.push(`Containment could not be read: ${failure}`);
  if (containment === null) {
    if (failure === null) lines.push("No containment record yet.");
    return lines.join("\n");
  }
  lines.push(
    `Weakest label: ${containment.weakest_label === null ? "None recorded" : enforcementLabel(containment.weakest_label)}`,
  );
  lines.push(
    `${operatingSystemLabel(containment.operating_system)} · policy ${String(containment.policy_version)} · probe ${String(containment.probe_version)}`,
  );
  const labels = new Set(containment.weakest_label === null ? [] : [containment.weakest_label]);
  for (const row of containment.properties) {
    lines.push(
      `${toolClassLabel(row.tool_class)} / ${propertyLabel(row.property)}: ${enforcementLabel(row.enforcement)} (${row.probed ? "checked" : "not probed"})`,
    );
    if (row.residual_risk !== null) lines.push(residualRiskText(row.residual_risk));
    labels.add(row.enforcement);
  }
  for (const integration of containment.integrations) {
    lines.push(
      `${integrationLabel(integration.integration)}: ${integrationStateLabel(integration.state)} · ${enforcementLabel(integration.enforcement)}`,
    );
    labels.add(integration.enforcement);
  }
  for (const label of labels) lines.push(`${enforcementLabel(label)}: ${enforcementMeaning(label)}`);
  return lines.join("\n");
}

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
