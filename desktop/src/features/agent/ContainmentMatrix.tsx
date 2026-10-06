import type { ReactElement } from "react";

import type { Enforcement, RunContainmentView } from "../../generated/bindings";
import {
  enforcementLabel,
  enforcementMeaning,
  integrationLabel,
  integrationStateLabel,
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
 * The enforcement matrix of a containment record, its integrations and what each label present
 * means with the residual risks of the weaker ones (REQ-053.8). Shared by a run's details and
 * Settings; the record and every label are the core's, this component only names them.
 */
export function ContainmentMatrix({ containment }: { containment: RunContainmentView }): ReactElement {
  const labels = presentLabels(containment);
  const risks = presentRisks(containment);
  return (
    <>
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
