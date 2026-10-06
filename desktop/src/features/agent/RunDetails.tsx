import type { ReactElement } from "react";

import type { AgentRun, Enforcement, RunContainmentView } from "../../generated/bindings";
import {
  enforcementLabel,
  enforcementMeaning,
  integrationLabel,
  integrationStateLabel,
  modelAndEffort,
  operatingSystemLabel,
  propertyLabel,
  residualRiskDocument,
  residualRiskText,
  toolClassLabel,
} from "./runPresentation";

/** The label a run shows for its weakest property, as a quiet tag (text always; color only adds). */
export function EnforcementTag({ enforcement }: { enforcement: Enforcement }): ReactElement {
  return (
    <span className="agent-enforcement" data-enforcement={enforcement}>
      {enforcementLabel(enforcement)}
    </span>
  );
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
  // The labels present in the record, each explained once.
  const labels = containment === null ? [] : presentLabels(containment);
  const risks = containment === null ? [] : presentRisks(containment);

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
          <ul className="agent-run-matrix" aria-label="Enforcement matrix">
            {containment.properties.map((row) => (
              <li key={`${row.tool_class}/${row.property}`} className="agent-run-matrix-row">
                <span className="agent-run-matrix-name">
                  <span className="agent-run-matrix-class">{toolClassLabel(row.tool_class)}</span>
                  {propertyLabel(row.property)}
                </span>
                <EnforcementTag enforcement={row.enforcement} />
                <span className="agent-run-matrix-probe">
                  {row.probed ? "Checked by the probe" : "Documented, not probed"}
                </span>
              </li>
            ))}
          </ul>
          {containment.integrations.length > 0 && (
            <ul className="agent-run-matrix" aria-label="Integrations">
              {containment.integrations.map((record) => (
                <li key={record.integration} className="agent-run-matrix-row">
                  <span className="agent-run-matrix-name">
                    <span className="agent-run-matrix-class">Integration</span>
                    {`${integrationLabel(record.integration)}: ${integrationStateLabel(record.state)}`}
                  </span>
                  <EnforcementTag enforcement={record.enforcement} />
                </li>
              ))}
            </ul>
          )}
          {labels.length > 0 && (
            <div className="agent-run-meanings">
              <p className="agent-run-details-caption">What the labels mean</p>
              <ul>
                {labels.map((label) => (
                  <li key={label}>
                    <span className="agent-run-details-term">{enforcementLabel(label)}</span>
                    {enforcementMeaning(label)}
                  </li>
                ))}
                {risks.map((risk) => (
                  <li key={risk}>{risk}</li>
                ))}
              </ul>
              <p className="agent-run-details-caption">{`Residual risks are documented in ${residualRiskDocument}.`}</p>
            </div>
          )}
        </>
      )}
    </div>
  );
}

/** Each enforcement label of the record once, in the order its rows list them. */
function presentLabels(containment: RunContainmentView): Enforcement[] {
  const seen = new Set<Enforcement>();
  for (const row of containment.properties) seen.add(row.enforcement);
  for (const record of containment.integrations) seen.add(record.enforcement);
  return [...seen];
}

/** The documented gap of every partial row, once. */
function presentRisks(containment: RunContainmentView): string[] {
  const risks = new Set<string>();
  for (const row of containment.properties) {
    if (row.residual_risk !== null) risks.add(residualRiskText(row.residual_risk));
  }
  return [...risks];
}
