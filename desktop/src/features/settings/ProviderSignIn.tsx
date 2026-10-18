import type { ReactElement } from "react";

import { Button, InfoButton } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { CopyButton } from "../agent/CopyButton";
import { DetailRow } from "./DetailRow";
import { providerNames, signInLabel } from "./providerState";

import "../agent/turnInput.css";

/**
 * What the sign-in buttons of a provider whose program Peer Spec can sign in (`sign_in_support.in_app`)
 * call. The program owns the browser flow; Peer Spec never sees a credential (SPEC-021 D3, REQ-135.2).
 */
export interface SignInActions {
  /** The program's sign-in is waiting for the person (its browser flow is open). */
  inProgress: boolean;
  signIn: () => void;
  signOut: () => void;
  /** Ends a sign-in that is waiting. */
  cancel: () => void;
}

/** Props of {@link ProviderSignIn}. */
export interface ProviderSignInProps {
  status: ProviderStatus;
  /** The sign-in buttons' calls; without them an in-app provider shows its state only. */
  actions?: SignInActions;
}

/** The value of the Sign-in row: what the program reported, worded for the details. */
function signInValue(status: ProviderStatus): { text: string; warning: boolean } {
  if (status.state === "NotInstalled") return { text: "Needs the program first", warning: false };
  const { sign_in: signIn } = status;
  if (signIn === "NotSignedIn") return { text: "Not signed in", warning: true };
  if (signIn === "NotRequired") return { text: "No sign-in needed", warning: false };
  if ("Unknown" in signIn) return { text: "Unknown", warning: true };
  return { text: `Signed in · ${signInLabel(status.provider, signIn).text}`, warning: false };
}

/**
 * The Sign-in block of a provider's details (SPEC-021 D3). The state is the program's own report,
 * "Unknown" with its reason behind an info icon when it was not read. A provider Peer Spec can sign
 * in offers Sign in, Cancel while the program's browser flow waits, and Sign out; any other provider
 * shows the command to run in a terminal with Copy, and no in-app login.
 */
export function ProviderSignIn({ status, actions }: ProviderSignInProps): ReactElement {
  const value = signInValue(status);
  const { sign_in: signIn, sign_in_support: support } = status;
  const signedIn = typeof signIn === "object" && "SignedIn" in signIn;
  const name = providerNames[status.provider];
  return (
    <>
      <DetailRow
        label="Sign-in"
        value={
          <>
            <span data-tone={value.warning ? "warning" : undefined}>{value.text}</span>
            {typeof signIn === "object" && "Unknown" in signIn && (
              <InfoButton title="Why the sign-in is unknown" details={signIn.Unknown.reason} />
            )}
          </>
        }
        actions={
          support.in_app && actions !== undefined ? (
            actions.inProgress ? (
              <>
                <span className="settings-secondary">Waiting for the browser…</span>
                <Button size="small" onClick={actions.cancel}>
                  Cancel
                </Button>
              </>
            ) : signedIn ? (
              <Button size="small" onClick={actions.signOut}>
                Sign out
              </Button>
            ) : (
              <Button size="small" variant="prominent" onClick={actions.signIn}>
                Sign in
              </Button>
            )
          ) : undefined
        }
      />
      {support.command !== null && !signedIn && status.state !== "NotInstalled" && (
        <div className="provider-command">
          <code>{support.command}</code>
          <CopyButton read={() => support.command ?? ""} />
          <InfoButton
            title={`How to sign in to ${name}`}
            details={`Run this command in a terminal, then come back: ${name} reports the sign-in, and the state here refreshes when this window regains focus or when you choose Check again. Peer Spec never asks for your credentials.`}
          />
        </div>
      )}
    </>
  );
}
