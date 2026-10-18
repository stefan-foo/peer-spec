import { useCallback, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { signInProvider, signOutProvider } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { useKeyedOperations } from "./useKeyedOperations";

/** Which sign-in button a {@link SignInFailure} belongs to. */
export type SignInAction = "sign-in" | "sign-out";

/** How the last Sign in or Sign out of one provider failed. */
export interface SignInFailure {
  action: SignInAction;
  message: string;
}

/**
 * What the Sign-in block of one provider needs: whether its browser sign-in waits for the person,
 * how the last Sign in or Sign out failed (`undefined` when it did not, or was cancelled) and the
 * buttons' calls. The program owns the browser flow; Peer Spec never sees a credential
 * (SPEC-021 D3, REQ-135.2). The calls matter only for a provider whose `sign_in_support.in_app` is set.
 */
export interface ProviderSignInControl {
  /** The program's sign-in is waiting for the person (its browser flow is open). */
  inProgress: boolean;
  failure: SignInFailure | undefined;
  /** Signs in through the program's own browser flow; does nothing while a run of this provider is going. */
  signIn: () => void;
  /** Signs out through the program; does nothing while a run of this provider is going. */
  signOut: () => void;
  /** Ends a sign-in that is waiting; the sign-in then returns quietly. */
  cancel: () => void;
}

/**
 * Sign in and Sign out for providers Peer Spec can sign in (SPEC-021 REQ-135.2): one run at a
 * time per provider, each a cancellable operation; Cancel cancels that operation. The core reads
 * the provider's sign-in again after a run and announces the updated setup, which every window
 * adopts. A sign-in the person cancelled returns to the previous state without a message. Runs
 * still going when the page goes are cancelled, so no provider login outlives it. The result gives
 * the {@link ProviderSignInControl} of any provider.
 */
export function useProviderSignIn(): (provider: ProviderKind) => ProviderSignInControl {
  const { running, start, cancel } = useKeyedOperations<ProviderKind, SignInAction>();
  const [failures, setFailures] = useState<ReadonlyMap<ProviderKind, SignInFailure>>(new Map());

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
      call: (provider: ProviderKind, operationId: string) => Promise<unknown>,
    ): void => {
      const started = start(provider, action, (operationId) => call(provider, operationId));
      if (started === undefined) return;
      setFailure(provider, null);
      started.then(
        () => undefined,
        (error: unknown) => {
          if (failureCode(error) !== "cancelled") {
            setFailure(provider, { action, message: describeFailure(error) });
          }
        },
      );
    },
    [start, setFailure],
  );

  return (provider) => ({
    inProgress: running.get(provider) === "sign-in",
    failure: failures.get(provider),
    signIn: () => {
      run(provider, "sign-in", signInProvider);
    },
    signOut: () => {
      run(provider, "sign-out", signOutProvider);
    },
    cancel: () => {
      cancel(provider).catch((error: unknown) => {
        setFailure(provider, { action: "sign-in", message: describeFailure(error) });
      });
    },
  });
}
