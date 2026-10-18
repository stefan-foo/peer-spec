import { useCallback, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { checkProvider, refreshSignIn } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { useKeyedOperations } from "./useKeyedOperations";

/** How the last check of one provider ended. */
export type CheckOutcome = { kind: "checked"; at: Date } | { kind: "failed"; message: string };

/** Which read a provider's running check is. */
type CheckAction = "check" | "refresh";

/** What {@link useProviderChecks} offers the Providers page. */
export interface ProviderChecks {
  /** The providers being checked right now. */
  checking: ReadonlyMap<ProviderKind, CheckAction>;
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
  const { running, start } = useKeyedOperations<ProviderKind, CheckAction>();
  const [outcomes, setOutcomes] = useState<ReadonlyMap<ProviderKind, CheckOutcome>>(new Map());

  const run = useCallback(
    (provider: ProviderKind, action: CheckAction, read: typeof checkProvider): void => {
      const finish = (outcome: CheckOutcome | null): void => {
        setOutcomes((held) => {
          const next = new Map(held);
          if (outcome === null) next.delete(provider);
          else next.set(provider, outcome);
          return next;
        });
      };
      void start(provider, action, (operationId) => read(provider, operationId))?.then(
        () => {
          finish({ kind: "checked", at: new Date() });
        },
        (error: unknown) => {
          finish(
            failureCode(error) === "cancelled" ? null : { kind: "failed", message: describeFailure(error) },
          );
        },
      );
    },
    [start],
  );
  const check = useCallback(
    (provider: ProviderKind): void => {
      run(provider, "check", checkProvider);
    },
    [run],
  );
  const refresh = useCallback(
    (provider: ProviderKind): void => {
      run(provider, "refresh", refreshSignIn);
    },
    [run],
  );

  return { checking: running, outcomes, check, refresh };
}
