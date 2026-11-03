import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Icon, PopUpButton } from "../../components";
import type { AgentMode, ProviderKind } from "../../generated/bindings";
import { providerMode, saveProviderMode } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { modeChoice, modeChoices } from "./accessChoices";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The row's label in Settings › Providers, which the Settings search matches. */
export const modeLabel = "Mode";

/** The names the Settings search matches for the row: its label and its choices. */
export const modeSearchTerms: readonly string[] = [modeLabel, ...modeChoices.map((choice) => choice.label)];

const modeInfo = {
  title: "About the mode",
  details:
    "Who answers the agent’s requests outside its rules, such as commands that need the network or writes outside the project. Discussions that choose their own mode keep it; the next turn uses the change.",
};

/**
 * One provider's default mode: the modes the core says it offers (no Auto review without the
 * provider's own reviewer), saved at once. A discussion that does not choose its own mode follows
 * the default of its model's provider.
 */
export function ProviderModeRow({ provider }: { provider: ProviderKind }): ReactElement {
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const [offered, setOffered] = useState<readonly AgentMode[]>([]);
  const settingsRevision = useSettingsRevision("Agent");
  const choice = useSavedChoice<AgentMode>(async (mode) => {
    await saveProviderMode(provider, mode);
  });
  const { load } = choice;
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    providerMode(provider).then(
      (modes) => {
        if (!current) return;
        setReadFailure(null);
        setOffered(modes.offered);
        load(modes.mode);
      },
      (error: unknown) => {
        if (current) setReadFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [provider, load, settingsRevision]);

  return (
    <SettingsRow
      label={modeLabel}
      info={modeInfo}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      {choice.value !== null && (
        <span className="settings-access-choice">
          <Icon name={modeChoice(choice.value).icon} size={14} />
          <PopUpButton<AgentMode>
            label={modeLabel}
            options={modeChoices.filter((option) => offered.includes(option.value))}
            value={choice.value}
            disabled={choice.busy}
            onChange={choice.choose}
          />
        </span>
      )}
    </SettingsRow>
  );
}
