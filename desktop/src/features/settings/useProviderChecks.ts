import { useCallback, useEffect, useRef, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { checkProvider, refreshSignIn } from "../../ipc/agentSettings";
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
  /**
   * Reads one provider's program and sign-in again, keeping its models (a window's return to the
   * foreground); does nothing while that provider's check runs.
   */
  refresh: (provider: ProviderKind) => void;
}

/**
 * Check again (SPEC-021 REQ-134.3): `check_provider` for one provider at a time, and the lighter
 * `refresh_sign_in` a window's return to the foreground starts (REQ-135.3), so the others
 * keep their facts and a running check of one provider never blocks another. The core announces
 * the updated setup, which every window adopts. Checks still running when the page goes are
 * cancelled, so no provider child outlives it.
 */
export function useProviderChecks(): ProviderChecks {
  const [checking, setChecking] = useState<ReadonlySet<ProviderKind>>(new Set());
  const [outcomes, setOutcomes] = useState<ReadonlyMap<ProviderKind, CheckOutcome>>(new Map());
  const operations = useRef(new Map<ProviderKind, string>());

  useEffect(() => {
    const running = operations.current;
    return () => {
      for (const id of running.values()) void cancelOperation(id).catch(() => undefined);
    };
  }, []);

  const run = useCallback((provider: ProviderKind, read: typeof checkProvider): void => {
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
    read(provider, operationId).then(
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
  const check = useCallback(
    (provider: ProviderKind): void => {
      run(provider, checkProvider);
    },
    [run],
  );
  const refresh = useCallback(
    (provider: ProviderKind): void => {
      run(provider, refreshSignIn);
    },
    [run],
  );

  return { checking, outcomes, check, refresh };
}
