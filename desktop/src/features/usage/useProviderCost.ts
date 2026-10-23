import { useEffect, useState } from "react";

import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { ProviderCost, ProviderKind } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { providerCost } from "../../ipc/usage";

/** What provider settings hold for one provider's reported cost. */
export interface ProviderCostState {
  /** The core's totals; `null` before the first read and after a failed one. */
  cost: ProviderCost | null;
  /** Why the totals could not be read; `null` when they could. */
  failure: string | null;
}

/** The key the coalesced read follows; no notice marks it, run notices request the reads. */
const costKey = (provider: ProviderKind): string => `provider-cost:${provider}`;

/**
 * The provider's reported cost across all its sessions, for provider settings. The core records a
 * session's cost when a run's usage report is saved, which announces the run, so the totals are
 * read again on run change notices (coalesced). Reading starts nothing and writes nothing.
 */
export function useProviderCost(provider: ProviderKind): ProviderCostState {
  const { cache } = useWorkbenchData();
  const [state, setState] = useState<(ProviderCostState & { provider: ProviderKind }) | null>(null);
  const request = useCoalescedRead(provider, costKey, async (kind, current) => {
    try {
      const cost = await providerCost(kind);
      if (current()) setState({ provider: kind, cost, failure: null });
    } catch (error: unknown) {
      if (current()) setState({ provider: kind, cost: null, failure: describeFailure(error) });
    }
  });
  useEffect(
    () =>
      cache.observeNotices((notices) => {
        if (notices.some(({ kind }) => typeof kind === "object" && "RunChanged" in kind)) request();
      }),
    [cache, request],
  );
  return state?.provider === provider
    ? { cost: state.cost, failure: state.failure }
    : { cost: null, failure: null };
}
