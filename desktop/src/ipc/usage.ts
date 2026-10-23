import type {
  ContextUsage,
  LimitsRefresh,
  ProviderCost,
  ProviderKind,
  ProviderLimits,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `provider_cost`: what the provider's sessions reported they cost, all of them ever, one total per
 * currency, from the core's cost ledger (kept when discussions are deleted). Starts nothing.
 */
export function providerCost(provider: ProviderKind): Promise<ProviderCost> {
  return call("provider_cost", { provider });
}

/**
 * `context_usage`: the discussion's current agent context usage, its own context or, in One
 * session, the specification's shared worker context. Reads stored run reports; starts nothing.
 */
export function contextUsage(conversationId: string): Promise<ContextUsage> {
  return call("context_usage", { conversation_id: conversationId });
}

/** `provider_limits`: the provider's limits held in memory, `Unread` after a restart. Starts nothing. */
export function providerLimits(provider: ProviderKind): Promise<ProviderLimits> {
  return call("provider_limits", { provider });
}

/**
 * `refresh_provider_limits`: reads the provider's account limits. `"Opened"` (a usage view opened)
 * reuses a read within the core's interval; `"Requested"` (the explicit Refresh) reads again. While
 * a refresh runs the call returns the held limits marked `refreshing`, and `ProviderLimitsChanged`
 * announces the settlement. Cancellable under `operationId`.
 */
export function refreshProviderLimits(
  operationId: string,
  provider: ProviderKind,
  trigger: LimitsRefresh,
): Promise<ProviderLimits> {
  return call("refresh_provider_limits", { operation_id: operationId, provider, trigger });
}
