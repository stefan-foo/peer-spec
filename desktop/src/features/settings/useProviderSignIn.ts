import { useCallback, useEffect, useRef, useState } from "react";

import type { ProviderKind, ProviderStatus } from "../../generated/bindings";
import { cancelSignIn, signInProvider, signOutProvider } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";

/** Which sign-in button a {@link SignInFailure} belongs to. */
export type SignInAction = "sign-in" | "sign-out";

/** How the last Sign in or Sign out of one provider failed. */
export interface SignInFailure {
  action: SignInAction;
  message: string;
}

/** What {@link useProviderSignIn} offers the Providers page. */
export interface ProviderSignInRuns {
  /** The providers whose browser sign-in is waiting for the person. */
  waiting: ReadonlySet<ProviderKind>;
  /** The failure of each provider's last Sign in or Sign out; a cancelled sign-in leaves none. */
  failures: ReadonlyMap<ProviderKind, SignInFailure>;
  /** Signs in through the provider's own browser flow; does nothing while a run of that provider is going. */
  signIn: (provider: ProviderKind) => void;
  /** Signs out through the provider's own program; does nothing while a run of that provider is going. */
  signOut: (provider: ProviderKind) => void;
  /** Ends a sign-in that is waiting; the sign-in then returns quietly. */
  cancel: (provider: ProviderKind) => void;
}

/**
 * Sign in and Sign out for providers Peer Spec can sign in (SPEC-021 REQ-135.2): one run at a
 * time per provider, each a cancellable operation. A finished run calls `onChanged`, which adopts
 * the core's updated setup (the core reads the provider's status again after it). A sign-in the
 * person cancelled returns to the previous state without a message. Runs still going when the page
 * goes are cancelled, so no provider login outlives it.
 */
export function useProviderSignIn(onChanged: () => Promise<void>): ProviderSignInRuns {
  const [waiting, setWaiting] = useState<ReadonlySet<ProviderKind>>(new Set());
  const [failures, setFailures] = useState<ReadonlyMap<ProviderKind, SignInFailure>>(new Map());
  const operations = useRef(new Map<ProviderKind, string>());
  const latest = useRef(onChanged);
  useEffect(() => {
    latest.current = onChanged;
  });

  useEffect(() => {
    const running = operations.current;
    return () => {
      for (const id of running.values()) void cancelOperation(id).catch(() => undefined);
    };
  }, []);

  const setFailure = useCallback((provider: ProviderKind, failure: SignInFailure | null): void => {
    setFailures((held) => {
      const next = new Map(held);
      if (failure === null) next.delete(provider);
      else next.set(provider, failure);
      return next;
    });
  }, []);

  const run = useCallback(
    (
      provider: ProviderKind,
      action: SignInAction,
      call: (provider: ProviderKind, operationId: string) => Promise<ProviderStatus>,
    ): void => {
      if (operations.current.has(provider)) return;
      const operationId = newOperationId();
      operations.current.set(provider, operationId);
      setFailure(provider, null);
      if (action === "sign-in") setWaiting((held) => new Set(held).add(provider));
      const finish = (failure: SignInFailure | null): void => {
        operations.current.delete(provider);
        setWaiting((held) => {
          const next = new Set(held);
          next.delete(provider);
          return next;
        });
        setFailure(provider, failure);
      };
      call(provider, operationId)
        .then(() => latest.current())
        .then(
          () => {
            finish(null);
          },
          (error: unknown) => {
            finish(failureCode(error) === "cancelled" ? null : { action, message: describeFailure(error) });
          },
        );
    },
    [setFailure],
  );

  const signIn = useCallback(
    (provider: ProviderKind): void => {
      run(provider, "sign-in", signInProvider);
    },
    [run],
  );
  const signOut = useCallback(
    (provider: ProviderKind): void => {
      run(provider, "sign-out", signOutProvider);
    },
    [run],
  );
  const cancel = useCallback(
    (provider: ProviderKind): void => {
      cancelSignIn(provider).catch((error: unknown) => {
        setFailure(provider, { action: "sign-in", message: describeFailure(error) });
      });
    },
    [setFailure],
  );

  return { waiting, failures, signIn, signOut, cancel };
}
