import type { ReactElement } from "react";

import { Icon, IconButton, InfoButton, useFocusAfterBusy, useMinuteClock } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { LimitsView } from "../usage/LimitsView";
import { limitsModel } from "../usage/usageModel";
import { useProviderLimits } from "../usage/useProviderLimits";
import { Searchable } from "./Searchable";

import "../usage/usage.css";

/** What the Settings search matches the usage limits by. */
export const limitsSearchTerms = ["Usage limits", "Account limits", "Refresh limits", "Rate limits"] as const;

const info = {
  title: "About usage limits",
  details:
    "The account limits this provider reports, with when they reset. Showing them reads them once from the provider; Refresh reads them again. Codex answers a model-free account read. Claude Code reports its limits during your own runs, so they show when they were last reported and cannot be refreshed here. A figure a provider does not report shows as unavailable.",
};

/**
 * The Usage limits block of one turned-on provider's details: its account limits in the rows the
 * context meter's popover shows (SPEC-012 U2, D9). Mounting it refreshes the limits once when the
 * provider offers a refresh (the core reuses a recent read), Refresh limits reads again, and
 * unmounting cancels a refresh still running. What a provider can report or refresh is the core's
 * `ProviderLimits`, not its name. Mount it only while the provider is on, so a turned-off provider
 * is never started.
 */
export function ProviderLimits({ provider }: { provider: ProviderKind }): ReactElement {
  const state = useProviderLimits(provider, true);
  const model = limitsModel(provider, state.limits, useMinuteClock());
  useFocusAfterBusy(state.refreshing);
  return (
    <Searchable terms={limitsSearchTerms}>
      <div className="provider-detail-heading">
        <h4>Usage limits</h4>
        <InfoButton title={info.title} details={info.details} />
        <span className="settings-spacer" />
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
    </Searchable>
  );
}
