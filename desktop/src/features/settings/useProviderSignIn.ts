import { useCallback, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { signInProvider, signInWithApiKey, signOutProvider } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { useKeyedOperations } from "./useKeyedOperations";

/** Which sign-in button a {@link SignInFailure} belongs to. */
export type SignInAction = "sign-in" | "sign-out";

/** The operation running for one provider: a button's, or the API key sheet's Save. */
type SignInOperation = SignInAction | "api-key";

/** How the last Sign in or Sign out of one provider failed. */
export interface SignInFailure {
  action: SignInAction;
  message: string;
}

/** How the API key sheet's Save ended: signed in, or cancelled by the person. A failure rejects. */
export type ApiKeyOutcome = "signed-in" | "cancelled";

/**
 * What the Sign-in block of one provider needs: whether its browser sign-in waits for the person,
 * how the last Sign in or Sign out failed (`undefined` when it did not, or was cancelled) and the
 * buttons' calls. The program owns the browser flow and stores the sign-in; Peer Spec only passes
 * an API key the person pastes on to the program, once (SPEC-021 D3, REQ-135.2). The calls matter
 * only for a provider whose `sign_in_support` offers them in the app.
 */
export interface ProviderSignInControl {
  /** The program's sign-in is waiting for the person (its browser flow is open). */
  inProgress: boolean;
  /** An API key is being passed to the program. */
  apiKeyInProgress: boolean;
  failure: SignInFailure | undefined;
  /** Signs in through the program's own browser flow; does nothing while a run of this provider is going. */
  signIn: () => void;
  /**
   * Passes `key` to the program's own key login. Resolves with how it ended; rejects with the
   * core's failure, which never quotes the key. Resolves "cancelled" without a call while another
   * run of this provider is going.
   */
  signInWithApiKey: (key: string) => Promise<ApiKeyOutcome>;
  /** Signs out through the program; does nothing while a run of this provider is going. */
  signOut: () => void;
  /** Ends a sign-in that is waiting; the sign-in then returns quietly. */
  cancel: () => void;
}

/**
 * Sign in, Use API key and Sign out for providers Peer Spec can sign in (SPEC-021 REQ-135.2): one
 * run at a time per provider, each a cancellable operation; Cancel cancels that operation. The core
 * reads the provider's sign-in again after a run and announces the updated setup, which every
 * window adopts. A sign-in the person cancelled returns to the previous state without a message.
 * Runs still going when the page goes are cancelled, so no provider login outlives it. The result
 * gives the {@link ProviderSignInControl} of any provider. The API key sheet shows its own failure,
 * so it is not kept here.
 */
export function useProviderSignIn(): (provider: ProviderKind) => ProviderSignInControl {
  const { running, start, cancel } = useKeyedOperations<ProviderKind, SignInOperation>();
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

  const passApiKey = useCallback(
    async (provider: ProviderKind, key: string): Promise<ApiKeyOutcome> => {
      const started = start(provider, "api-key", (operationId) =>
        signInWithApiKey(provider, key, operationId),
      );
      if (started === undefined) return "cancelled";
      setFailure(provider, null);
      try {
        await started;
        return "signed-in";
      } catch (error: unknown) {
        if (failureCode(error) === "cancelled") return "cancelled";
        throw error;
      }
    },
    [start, setFailure],
  );

  return (provider) => ({
    inProgress: running.get(provider) === "sign-in",
    apiKeyInProgress: running.get(provider) === "api-key",
    failure: failures.get(provider),
    signIn: () => {
      run(provider, "sign-in", signInProvider);
    },
    signInWithApiKey: (key) => passApiKey(provider, key),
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
