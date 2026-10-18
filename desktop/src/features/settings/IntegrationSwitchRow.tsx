import { type ReactElement, useEffect } from "react";

import { Switch } from "../../components";
import { updateAgentSwitches, updateCodexSettings } from "../../ipc/agentSettings";
import { useAgentModels } from "../composer/AgentModels";
import { isCodexSwitch, type SwitchField, withSwitch } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow, type SettingsRowProps } from "./SettingsRow";

/** Props of {@link IntegrationSwitchRow}. */
export interface IntegrationSwitchRowProps {
  label: string;
  field: SwitchField;
  info: NonNullable<SettingsRowProps["info"]>;
  /** The integration runs outside the command sandbox, so it carries the tag while it is on (D19). */
  runsOutsideSandbox?: boolean;
}

/**
 * One provider switch (a Codex integration or the shared diagnostics switch). It saves at once as
 * a read-modify-write of the section that holds it (Codex's or the shared one), so another setting
 * changed meanwhile is not overwritten. The switches exist without a default model, so the row
 * works before one is chosen, and nothing is discovered or started by a change.
 */
export function IntegrationSwitchRow({
  label,
  field,
  info,
  runsOutsideSandbox = false,
}: IntegrationSwitchRowProps): ReactElement {
  const { switches, switchesSaved, noteFailure } = useAgentModels();
  const choice = useSavedChoice<boolean>(async (enabled) => {
    try {
      if (isCodexSwitch(field)) {
        const saved = await updateCodexSettings((codex) => withSwitch(codex, field, enabled));
        switchesSaved({ [field]: saved[field] });
      } else {
        switchesSaved(await updateAgentSwitches((shared) => withSwitch(shared, field, enabled)));
      }
    } catch (error: unknown) {
      noteFailure(error);
      throw error;
    }
  });
  const { load } = choice;
  useEffect(() => {
    if (switches !== undefined) load(switches[field]);
  }, [switches, field, load]);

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
