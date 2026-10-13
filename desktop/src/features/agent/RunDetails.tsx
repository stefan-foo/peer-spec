import type { AgentRun, RunContainmentView } from "../../generated/bindings";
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
