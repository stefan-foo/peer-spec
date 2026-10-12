import { useCallback, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import type { LimitsRefresh, ProviderKind, ProviderLimits } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { providerLimits, refreshProviderLimits } from "../../ipc/usage";

/** What a usage view holds for one provider's account limits. */
export interface ProviderLimitsState {
  /** The core's held limits; `null` before the first read. */
  limits: ProviderLimits | null;
  /** The reading or refresh call itself failed (the core's recorded failure is part of `limits`). */
  failure: string | null;
  /** This view's refresh is running, or the core reports one running. */
  refreshing: boolean;
  /** The explicit Refresh limits. Does nothing while a refresh runs or when the provider offers none. */
  refresh: () => void;
}

/**
 * The provider's account limits for a usage view (SPEC-012 U2, D9). While the view is `open` it
 * follows `ProviderLimitsChanged`, and opening it refreshes the limits once with `Opened` when the
 * provider offers a refresh (the core reuses a recent read and coalesces a running one);
 * {@link ProviderLimitsState.refresh} asks again with `Requested`. A refresh still running when
 * the view closes or goes is cancelled. Rendering alone never refreshes: a view that is not open
 * reads nothing.
 */
export function useProviderLimits(provider: ProviderKind | null, open: boolean): ProviderLimitsState {
  const active = open && provider !== null ? provider : null;
  const [state, setState] = useState<{
    provider: ProviderKind;
    limits: ProviderLimits | null;
    failure: string | null;
  } | null>(null);
  const [running, setRunning] = useState(false);
  // The refresh in flight and the view generation it belongs to.
  const operation = useRef<string | null>(null);
  const generation = useRef(0);

  useCoalescedRead(active, entityKeys.providerLimits, async (kind, current) => {
    try {
      const limits = await providerLimits(kind);
      if (current())
        setState((held) => ({
          provider: kind,
          limits,
          failure: held?.provider === kind ? held.failure : null,
        }));
    } catch (error: unknown) {
      if (current()) setState({ provider: kind, limits: null, failure: describeFailure(error) });
    }
  });

  const refreshWith = useCallback(async (kind: ProviderKind, trigger: LimitsRefresh, mine: number) => {
    const id = newOperationId();
    operation.current = id;
    setRunning(true);
    try {
      const limits = await refreshProviderLimits(id, kind, trigger);
      if (generation.current === mine) setState({ provider: kind, limits, failure: null });
    } catch (error: unknown) {
      // A refresh cancelled by closing the view is not a failure.
      if (generation.current === mine && failureCode(error) !== "cancelled") {
        setState((held) => ({
          provider: kind,
          limits: held?.provider === kind ? held.limits : null,
          failure: describeFailure(error),
        }));
      }
    } finally {
      if (operation.current === id) {
        operation.current = null;
        if (generation.current === mine) setRunning(false);
      }
    }
  }, []);

  // Opening the view: read what the core holds, then refresh once when the provider offers it.
  useEffect(() => {
    if (active === null) return;
    generation.current += 1;
    const mine = generation.current;
    void (async () => {
      try {
        const held = await providerLimits(active);
        if (generation.current !== mine) return;
        setState({ provider: active, limits: held, failure: null });
        if (held.refresh === "Available") await refreshWith(active, "Opened", mine);
      } catch (error: unknown) {
        if (generation.current === mine)
          setState({ provider: active, limits: null, failure: describeFailure(error) });
      }
    })();
    return () => {
      // Closing the view (or leaving the page) ends a refresh it started.
      generation.current += 1;
      const id = operation.current;
      operation.current = null;
      setRunning(false);
      if (id !== null) void cancelOperation(id).catch(() => undefined);
    };
  }, [active, refreshWith]);

  const limits = state?.provider === active ? state.limits : null;
  const refresh = useCallback(() => {
    if (active === null || operation.current !== null || limits?.refresh !== "Available") return;
    void refreshWith(active, "Requested", generation.current);
  }, [active, limits?.refresh, refreshWith]);

  return {
    limits,
    failure: state?.provider === active ? state.failure : null,
    refreshing: running || limits?.refreshing === true,
    refresh,
  };
}
