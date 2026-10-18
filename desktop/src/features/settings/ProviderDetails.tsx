import type { ReactElement } from "react";

import { InfoButton, InlineNotice } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { DetailRow } from "./DetailRow";
import { GuardedButton } from "./GuardedButton";
import { ProviderLimits } from "./ProviderLimits";
import { ProviderOptions } from "./ProviderOptions";
import { ProviderProgram } from "./ProviderProgram";
import { ProviderProtection } from "./ProviderProtection";
import { ProviderSignIn, type SignInActions } from "./ProviderSignIn";
import { installStateView, modelSourceView, providerNames, termsText } from "./providerState";
import type { ProviderSettingsValue } from "./providerSettings";
import { Searchable } from "./Searchable";
import type { CheckOutcome } from "./useProviderChecks";
import type { SignInFailure } from "./useProviderSignIn";

/** Props of {@link ProviderDetails}. */
export interface ProviderDetailsProps {
  status: ProviderStatus;
  /** The saved program settings; `undefined` while they are read. */
  settings: ProviderSettingsValue | undefined;
  /** This provider is being checked. */
  checking: boolean;
  /** How the last check ended; `undefined` before one. */
  outcome: CheckOutcome | undefined;
  onCheck: () => void;
  onSave: (next: ProviderSettingsValue) => Promise<void>;
  /** The sign-in buttons' calls for a provider whose program Peer Spec can sign in. */
  signInActions?: SignInActions;
  /** How the last Sign in or Sign out failed; `undefined` when it did not, or was cancelled. */
  signInFailure: SignInFailure | undefined;
}

/** "Checked 14:02": when the last check of this provider finished, in the person's locale. */
function checkedText(at: Date): string {
  return `Checked ${at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}`;
}

/** A heading of the details with the fixed height of the neighbouring rows. */
function DetailHeading({ title }: { title: string }): ReactElement {
  return (
    <div className="provider-detail-heading">
      <h4>{title}</h4>
    </div>
  );
}

/**
 * One provider's details (SPEC-021 D2): the Program with its Version and Sign-in, Usage limits,
 * the provider's own options and its Protection, under a header with the terms info (D9) and Check
 * again, which reads this provider only. A provider that is off shows its program settings,
 * options and protection and nothing that needs the program to run: no version, sign-in or
 * limits. Nothing here starts a provider except Check again, Find and the limits of a provider that is on.
 */
export function ProviderDetails({
  status,
  settings,
  checking,
  outcome,
  onCheck,
  onSave,
  signInActions,
  signInFailure,
}: ProviderDetailsProps): ReactElement {
  const { provider, enabled } = status;
  const name = providerNames[provider];
  const view = installStateView(provider, status.state);
  const modelSource = modelSourceView(provider, status.model_source);
  return (
    <section className="provider-details" aria-label={`${name} details`}>
      <div className="provider-detail-header">
        <h3>{name}</h3>
        <InfoButton title={`About ${name} and terms`} details={termsText(provider)} />
        <span className="settings-spacer" />
        {outcome?.kind === "checked" && !checking && (
          <span className="settings-caption">{checkedText(outcome.at)}</span>
        )}
        <GuardedButton
          disabled={checking}
          refusal={enabled ? null : `Turn on ${name} to check it`}
          onClick={onCheck}
        >
          {checking ? "Checking…" : "Check again"}
        </GuardedButton>
      </div>
      {outcome?.kind === "failed" && (
        <InlineNotice title={`${name} could not be checked`}>{outcome.message}</InlineNotice>
      )}
      {signInFailure !== undefined && (
        <InlineNotice
          title={`${name} could not be ${signInFailure.action === "sign-in" ? "signed in" : "signed out"}`}
        >
          {signInFailure.message}
        </InlineNotice>
      )}
      {enabled && view.guidance !== null && (
        <InlineNotice severity="warning" title={`${name}: ${view.label.toLowerCase()}`}>
          {view.guidance}
        </InlineNotice>
      )}
      <DetailHeading title="Status" />
      <ProviderProgram
        status={status}
        settings={settings}
        checking={checking}
        onSave={onSave}
        onFind={onCheck}
      />
      {enabled && (
        <ProviderSignIn
          status={status}
          {...(signInActions === undefined ? {} : { actions: signInActions })}
        />
      )}
      {enabled && (
        <DetailRow
          label="Models"
          value={<span>{modelSource.label}</span>}
          actions={
            modelSource.explanation === null ? undefined : (
              <InfoButton title={`About the ${name} model list`} details={modelSource.explanation} />
            )
          }
        />
      )}
      {enabled && <ProviderLimits provider={provider} />}
      <DetailHeading title="Options" />
      <ProviderOptions provider={provider} />
      <Searchable terms={["Protection"]}>
        <DetailHeading title="Protection" />
        <ProviderProtection status={status} />
      </Searchable>
    </section>
  );
}
