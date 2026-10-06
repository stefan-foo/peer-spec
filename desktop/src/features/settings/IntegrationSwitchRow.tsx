import { type ReactElement, useEffect } from "react";

import { Switch } from "../../components";
import { agentConfiguration } from "../../ipc/composer";
import { configureAgent } from "../../ipc/agentSettings";
import { useAgentModels } from "../composer/AgentModels";
import { type IntegrationField, integrationValue, withIntegration } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow, type SettingsRowProps } from "./SettingsRow";

/** Why a switch cannot change yet: the core keeps the switches in the provider selection, which needs a model. */
export const chooseDefaultModelFirst = "Choose a default model on the Agent page first";

/** Props of {@link IntegrationSwitchRow}. */
export interface IntegrationSwitchRowProps {
  label: string;
  field: IntegrationField;
  info: NonNullable<SettingsRowProps["info"]>;
  /** The integration runs outside the command sandbox, so it carries the tag while it is on (D19). */
  runsOutsideSandbox?: boolean;
}

/**
 * One switch of the saved provider selection (an integration or the diagnostics switch). It saves
 * at once as a read-modify-write of the selection, so another switch changed meanwhile is not
 * overwritten, and the core validates it against a fresh discovery. It stays disabled, with the
 * reason shown, until a default model is saved (the fallback of G2).
 */
export function IntegrationSwitchRow({
  label,
  field,
  info,
  runsOutsideSandbox = false,
}: IntegrationSwitchRowProps): ReactElement {
  const models = useAgentModels();
  const { configuration, configurationSaved, noteFailure } = models;
  const choice = useSavedChoice<boolean>(async (enabled) => {
    try {
      const saved = await agentConfiguration();
      if (saved === null) throw new Error(chooseDefaultModelFirst);
      const next = withIntegration(saved, field, enabled);
      await configureAgent(next);
      configurationSaved(next);
    } catch (error: unknown) {
      noteFailure(error);
      throw error;
    }
  });
  const { load } = choice;
  useEffect(() => {
    if (configuration !== undefined && configuration !== null) load(integrationValue(configuration, field));
  }, [configuration, field, load]);

  return (
    <SettingsRow
      label={label}
      tag={runsOutsideSandbox && choice.value === true ? "Not sandboxed" : undefined}
      info={info}
      status={choice.status}
      onRetry={choice.retry}
    >
      <Switch label={label} checked={choice.value === true} disabled={choice.busy} onChange={choice.choose} />
    </SettingsRow>
  );
}

/**
 * The one line that tells why the switches are disabled, shown once per page above them while no
 * default model is saved. It is a required decision, so it stays visible rather than in a popover.
 */
export function DefaultModelReason(): ReactElement | null {
  const { configuration } = useAgentModels();
  return configuration === null ? <p className="settings-caption">{chooseDefaultModelFirst}.</p> : null;
}
