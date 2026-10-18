import type {
  ModelVisibilityRow,
  ProviderKind,
  ProviderModelGroup,
  ProviderStatus,
} from "../../generated/bindings";

/** One provider's part of the Models table. */
export interface ModelGroup {
  provider: ProviderKind;
  /** The provider's status when the core reported one; models can outlive a status that is not ready. */
  status: ProviderStatus | undefined;
  /** The provider's model rows in the core's order; empty when it offers none. */
  rows: ModelVisibilityRow[];
  /** The core's counts and group-toggle eligibility; `undefined` for a provider that lists no models. */
  counts: ProviderModelGroup | undefined;
}

/**
 * The groups of the Models table: every provider the core reports a status for, in the core's
 * order, then any other provider that still has model rows, in the core's order of its groups. A
 * provider that is off or not ready has no rows and keeps its group, so the page can say why.
 */
export function modelGroups(
  rows: readonly ModelVisibilityRow[],
  counts: readonly ProviderModelGroup[],
  statuses: readonly ProviderStatus[],
): ModelGroup[] {
  const reported = statuses.map((status) => status.provider);
  const providers = [
    ...reported,
    ...counts.map((group) => group.provider).filter((provider) => !reported.includes(provider)),
  ];
  return providers.map((provider) => ({
    provider,
    status: statuses.find((status) => status.provider === provider),
    rows: rows.filter((row) => row.model.provider === provider),
    counts: counts.find((group) => group.provider === provider),
  }));
}
