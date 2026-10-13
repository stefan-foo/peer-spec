import type { ReactElement } from "react";

import { Icon, IconButton, useFocusAfterBusy, useMinuteClock } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { useAgentModels } from "../composer/AgentModels";
import { LimitsView } from "../usage/LimitsView";
import { limitsModel } from "../usage/usageModel";
import { useProviderLimits } from "../usage/useProviderLimits";
import { providerNames } from "./providerState";
import { Searchable } from "./Searchable";
import { SettingsSection } from "./SettingsSection";

import "../usage/usage.css";

/** The providers in selector order. */
const providerKinds: readonly ProviderKind[] = ["Codex", "ClaudeCode"];

/** What the Settings search matches the usage limits section by. */
export const limitsSearchTerms = ["Usage limits", "Account limits", "Refresh limits", "Rate limits"] as const;

const info = {
  title: "About usage limits",
  details:
    "The account limits each provider reports, with when they reset. Opening this page reads them once from the provider; Refresh reads them again. Codex answers a model-free account read. Claude Code reports its limits during your own runs, so they show when they were last reported and cannot be refreshed here. A figure a provider does not report shows as unavailable.",
};

/** One enabled provider's limits; mounted only while the provider is on, so a turned-off one is never started. */
function ProviderLimits({ provider }: { provider: ProviderKind }): ReactElement {
  const state = useProviderLimits(provider, true);
  const model = limitsModel(provider, state.limits, useMinuteClock());
  useFocusAfterBusy(state.refreshing);
  return (
    <div className="usage-provider">
      <div className="usage-provider-header">
        <h4>{providerNames[provider]}</h4>
        <span className="usage-spacer" />
        <IconButton
          size="small"
          label={
            model.refreshUnavailable !== null
              ? `Refresh limits: ${model.refreshUnavailable}`
              : state.refreshing
                ? "Refreshing limits"
                : "Refresh limits"
          }
          icon={
            state.refreshing ? (
              <span className="usage-spinner" aria-hidden="true" />
            ) : (
              <Icon name="refresh" size={14} />
            )
          }
          disabled={!model.canRefresh || state.refreshing}
          onClick={state.refresh}
        />
      </div>
      <LimitsView provider={provider} state={state} />
    </div>
  );
}

/**
 * The usage limits section of the Agent page (SPEC-012 U2, D9): each turned-on provider's account
 * limits in the rows the context meter's popover shows. Opening the page refreshes the limits once
 * (the core reuses a recent read), Refresh limits reads again, and leaving the page cancels a
 * refresh still running. A provider that is off is listed as off and started never.
 */
export function AgentLimitsSettings(): ReactElement {
  const { setup } = useAgentModels();
  return (
    <Searchable terms={limitsSearchTerms}>
      <SettingsSection
        title="Usage limits"
        description="What each provider reports for your account."
        info={info}
      >
        {providerKinds.map((provider) => {
          const status = setup?.providers.find((candidate) => candidate.provider === provider);
          // Until a discovery says which providers are on, none is started for its limits.
          if (status === undefined) return null;
          return status.enabled ? (
            <ProviderLimits key={provider} provider={provider} />
          ) : (
            <div key={provider} className="usage-provider">
              <div className="usage-provider-header">
                <h4>{providerNames[provider]}</h4>
                <span className="settings-secondary">Off</span>
              </div>
            </div>
          );
        })}
      </SettingsSection>
    </Searchable>
  );
}
