import { useCallback, useEffect, useRef, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { checkProvider } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";

/** How the last check of one provider ended. */
export type CheckOutcome = { kind: "checked"; at: Date } | { kind: "failed"; message: string };

/** What {@link useProviderChecks} offers the Providers page. */
export interface ProviderChecks {
  /** The providers being checked right now. */
  checking: ReadonlySet<ProviderKind>;
  /** The outcome of each provider's last finished check; a cancelled check leaves none. */
  outcomes: ReadonlyMap<ProviderKind, CheckOutcome>;
  /** Checks one provider again; does nothing while that provider's check runs. */
  check: (provider: ProviderKind) => void;
}

/**
 * Check again (SPEC-021 REQ-134.3): `check_provider` for one provider at a time, so the others
 * keep their facts and a running check of one provider never blocks another. A finished check
 * calls `onChecked`, which adopts the core's updated setup. Checks still running when the page
 * goes are cancelled, so no provider child outlives it.
 */
export function useProviderChecks(onChecked: () => Promise<void>): ProviderChecks {
  const [checking, setChecking] = useState<ReadonlySet<ProviderKind>>(new Set());
  const [outcomes, setOutcomes] = useState<ReadonlyMap<ProviderKind, CheckOutcome>>(new Map());
  const operations = useRef(new Map<ProviderKind, string>());
  const latest = useRef(onChecked);
  useEffect(() => {
    latest.current = onChecked;
  });

  useEffect(() => {
    const running = operations.current;
    return () => {
      for (const id of running.values()) void cancelOperation(id).catch(() => undefined);
    };
  }, []);

  const check = useCallback((provider: ProviderKind): void => {
    if (operations.current.has(provider)) return;
    const operationId = newOperationId();
    operations.current.set(provider, operationId);
    setChecking((held) => new Set(held).add(provider));
    const finish = (outcome: CheckOutcome | null): void => {
      operations.current.delete(provider);
      setChecking((held) => {
        const next = new Set(held);
        next.delete(provider);
        return next;
      });
      setOutcomes((held) => {
        const next = new Map(held);
        if (outcome === null) next.delete(provider);
        else next.set(provider, outcome);
        return next;
      });
    };
    checkProvider(provider, operationId)
      .then(() => latest.current())
      .then(
        () => {
          finish({ kind: "checked", at: new Date() });
        },
        (error: unknown) => {
          finish(
            failureCode(error) === "cancelled" ? null : { kind: "failed", message: describeFailure(error) },
          );
        },
      );
  }, []);

  return { checking, outcomes, check };
}
