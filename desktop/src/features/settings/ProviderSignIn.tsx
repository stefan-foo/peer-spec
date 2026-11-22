import { type ReactElement, useState } from "react";

import { Button, InfoButton } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { DetailRow } from "./DetailRow";
import { OpenCodeSignIn } from "./OpenCodeSignIn";
import { ProviderApiKeyDialog } from "./ProviderApiKeyDialog";
import { ProviderCommand } from "./ProviderCommand";
import { signInLabel } from "./providerState";
import type { ProviderSignInControl } from "./useProviderSignIn";

import "../agent/turnInput.css";

/** Props of {@link ProviderSignIn}. */
export interface ProviderSignInProps {
  status: ProviderStatus;
  /** The sign-in buttons' calls; used for a provider whose `sign_in_support` offers them in the app. */
  signIn: ProviderSignInControl;
}

/** The value of the Sign-in row: what the program reported, worded for the details. */
function signInValue(status: ProviderStatus): { text: string; warning: boolean } {
  if (status.state === "NotInstalled") return { text: "Needs the program first", warning: false };
  const { sign_in: signIn } = status;
  const label = signInLabel(status.provider, signIn);
  const signedIn = typeof signIn === "object" && "SignedIn" in signIn;
  return {
    text: signedIn ? `Signed in · ${label.text}` : label.tone === "unknown" ? "Unknown" : label.text,
    warning: signIn === "NotSignedIn" || label.tone === "unknown",
  };
}

/**
 * The Sign-in block of a provider's details (SPEC-021 D3). The state is the program's own report
 * ("Signed in · API key", "Signed in · ChatGPT plan (Plus)"), "Unknown" with its reason behind an
 * info icon when it was not read. While signed out, a provider that offers an API key gets Use API
 * key…, which opens the key sheet, unless it duplicates the terminal sign-in command; a provider
 * Peer Spec can sign in offers Sign in, Cancel while
 * the program's browser flow waits, and Sign out; any other provider shows the command to run in a
 * terminal with Copy, and no in-app login.
 */
export function ProviderSignIn({ status, signIn: control }: ProviderSignInProps): ReactElement {
  const [keySheet, setKeySheet] = useState(false);
  const value = signInValue(status);
  const { sign_in: signIn, sign_in_support: support } = status;
  const signedIn = typeof signIn === "object" && "SignedIn" in signIn;
  const installed = status.state !== "NotInstalled";
  const keyUsesSignInCommand =
    typeof support.api_key === "object" && support.api_key.Command.command === support.command;
  const offersKey = support.api_key !== "NotOffered" && !keyUsesSignInCommand && installed && !signedIn;
  const name = status.display_name;
  const useKey = offersKey && !control.inProgress && (
    <Button
      size="small"
      onClick={() => {
        setKeySheet(true);
      }}
    >
      Use API key…
    </Button>
  );
  return (
    <>
      <DetailRow
        label="Sign-in"
        value={
          <>
            <span data-tone={value.warning ? "warning" : undefined}>{value.text}</span>
            {typeof signIn === "object" && "Unknown" in signIn && (
              <InfoButton
                title={
                  status.provider === "opencode"
                    ? "About OpenCode authentication"
                    : "Why the sign-in is unknown"
                }
                details={signIn.Unknown.reason}
              />
            )}
          </>
        }
        actions={
          support.in_app ? (
            control.inProgress ? (
              <>
                <span className="settings-secondary">Waiting for the browser…</span>
                <Button size="small" onClick={control.cancel}>
                  Cancel
                </Button>
              </>
            ) : signedIn ? (
              <Button size="small" onClick={control.signOut}>
                Sign out
              </Button>
            ) : (
              <>
                {useKey}
                <Button size="small" variant="prominent" onClick={control.signIn}>
                  Sign in
                </Button>
              </>
            )
          ) : (
            useKey || undefined
          )
        }
      />
      {support.command !== null &&
        !signedIn &&
        installed &&
        (status.provider === "opencode" ? (
          <OpenCodeSignIn command={support.command} version={status.version} />
        ) : (
          <ProviderCommand
            command={support.command}
            infoTitle={`How to sign in to ${name}`}
            info={
              status.provider === "antigravity"
                ? "Run this command in a terminal to sign in with Google, then choose Check again. To use a Gemini API key instead, set GEMINI_API_KEY in your environment and restart Peer Spec."
                : `Run this command in a terminal, then come back: ${name} reports the sign-in, and the state here refreshes when this window regains focus or when you choose Check again. ${name} keeps the sign-in; Peer Spec never sees your credentials.`
            }
          />
        ))}
      {keySheet && (
        <ProviderApiKeyDialog
          status={status}
          signIn={control}
          onClose={() => {
            setKeySheet(false);
          }}
        />
      )}
    </>
  );
}
