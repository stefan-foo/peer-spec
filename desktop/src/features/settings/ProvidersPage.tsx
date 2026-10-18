import { type ReactElement, useContext, useEffect, useRef, useState } from "react";

import { Button, InlineNotice, LoadingStatus, SelectableList, Switch } from "../../components";
import type { ProviderKind, ProviderStatus } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { useAgentModels } from "../composer/AgentModels";
import { limitsSearchTerms } from "./ProviderLimits";
import { providerOptionsSearchTerms, optionSearchTerms } from "./ProviderOptions";
import { ProviderDetails } from "./ProviderDetails";
import { providerNames, providerRowSummary } from "./providerState";
import { useProviderSettings } from "./providerSettings";
import { SettingsPage } from "./SettingsPage";
import { SettingsSearchContext, matchesQuery } from "./settingsSearch";
import { useProviderChecks } from "./useProviderChecks";
import { useProviderSignIn } from "./useProviderSignIn";

/** What the Settings search matches the Providers section by, besides its title. */
export const providersSearchTerms: readonly string[] = [
  ...Object.values(providerNames),
  "Program",
  "Sign in",
  "Sign out",
  "Check again",
  "Protection",
  "Check protection",
  ...limitsSearchTerms,
  ...providerOptionsSearchTerms,
];

/** Whether the person signs in outside Peer Spec (a command to run), so the state may change while the window is away. */
function signsInElsewhere(status: ProviderStatus): boolean {
  return !status.sign_in_support.in_app && status.sign_in_support.command !== null;
}

/** The dot of a row: ready, blocked or not known (the provider is off, or its sign-in is unknown). */
function rowDot(status: ProviderStatus, checking: boolean): "ready" | "unavailable" | undefined {
  if (!status.enabled || checking) return undefined;
  const summary = providerRowSummary(status, false);
  if (summary.unavailable || summary.signIn?.tone === "unknown") return "unavailable";
  return "ready";
}

/** The text of a provider's row under its name: state, version and how it is signed in. */
function RowSummary({ status, checking }: { status: ProviderStatus; checking: boolean }): ReactElement {
  const summary = providerRowSummary(status, checking);
  return (
    <small className="provider-row-summary">
      <span data-tone={summary.unavailable ? "warning" : undefined}>{summary.state}</span>
      {summary.version !== null && <span>{summary.version}</span>}
      {summary.signIn !== null && (
        <span data-tone={summary.signIn.tone} className="provider-row-signin">
          <span>{summary.signIn.text}</span>
        </span>
      )}
    </small>
  );
}

/** Props of {@link ProvidersPage}. */
export interface ProvidersPageProps {
  /** Selects that provider's row, for each new object (a link from another page). */
  request?: { provider: ProviderKind } | undefined;
}

/**
 * The Providers page (SPEC-021 D2): one row for each provider the core reports, in the core's
 * order, with its state, version, how it is signed in and the Use switch; the selected row's details
 * sit beside the list when the page is wide and under it when it is narrow (a container query on
 * the page, never a window width). Turning a provider on or off saves its section and checks that
 * provider only, so it is discovered without a restart. Check again reads one provider; the window
 * regaining focus reads the program and sign-in of the providers whose sign-in happens outside Peer
 * Spec (a command in a terminal) again, once per focus, keeping their models. A provider Peer Spec can sign in gets Sign in, Cancel and Sign out; the
 * program opens its own browser flow and the page adopts the status the core returns. Rendering starts nothing beyond the limits of the selected provider
 * when it is on.
 */
export function ProvidersPage({ request }: ProvidersPageProps): ReactElement {
  const models = useAgentModels();
  const { setup, discover, discovering, refusal } = models;
  const providers = setup?.providers;
  const kinds = (providers ?? []).map((status) => status.provider);
  const { settings, failure: readFailure, save } = useProviderSettings(kinds);
  const checks = useProviderChecks();
  const signIns = useProviderSignIn();
  const [chosen, setChosen] = useState<ProviderKind | undefined>(request?.provider);
  // A link from another page selects that provider's row (adjusted while rendering, not in an effect).
  const [seenRequest, setSeenRequest] = useState(request);
  if (request !== seenRequest) {
    setSeenRequest(request);
    if (request !== undefined) setChosen(request.provider);
  }
  const [saving, setSaving] = useState<ProviderKind | null>(null);
  const [saveFailure, setSaveFailure] = useState<string | null>(null);
  const { query, titleMatches } = useContext(SettingsSearchContext);

  // The window regaining focus reads the sign-in of the providers that sign in elsewhere again, once per focus.
  const latest = useRef({ providers, refresh: checks.refresh });
  useEffect(() => {
    latest.current = { providers, refresh: checks.refresh };
  });
  useEffect(() => {
    const onFocus = (): void => {
      for (const status of latest.current.providers ?? []) {
        if (status.enabled && signsInElsewhere(status)) latest.current.refresh(status.provider);
      }
    };
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  // A search for one provider's option shows that provider's details.
  const searched =
    query === "" || titleMatches
      ? undefined
      : (providers ?? []).find(
          (status) =>
            matchesQuery(query, providerNames[status.provider]) ||
            optionSearchTerms(status.provider).some((term) => matchesQuery(query, term)),
        );
  const selected =
    searched ?? (providers ?? []).find((status) => status.provider === chosen) ?? providers?.[0];

  const toggle = async (status: ProviderStatus, enabled: boolean): Promise<void> => {
    const current = settings[status.provider];
    if (current === undefined) return;
    setSaveFailure(null);
    setSaving(status.provider);
    try {
      await save(status.provider, { ...current, enabled });
      checks.check(status.provider);
    } catch (error: unknown) {
      setSaveFailure(describeFailure(error));
    } finally {
      setSaving(null);
    }
  };

  const saveProgram = async (status: ProviderStatus, next: Parameters<typeof save>[1]): Promise<void> => {
    await save(status.provider, next);
    checks.check(status.provider);
  };

  return (
    <SettingsPage title="Providers" wide>
      {refusal !== null && (
        <InlineNotice severity="warning" title="Agents cannot start turns on this computer yet">
          {refusal.message}
        </InlineNotice>
      )}
      {providers !== undefined && providers.every((status) => !status.enabled) && (
        <InlineNotice severity="warning" title="No provider is on">
          Reading and discussions work, but no agent can answer or propose changes. Turn on a provider below.
        </InlineNotice>
      )}
      {readFailure !== null && <InlineNotice>{readFailure}</InlineNotice>}
      {saveFailure !== null && <InlineNotice>{saveFailure}</InlineNotice>}
      {providers === undefined ? (
        discovering ? (
          <LoadingStatus>Checking providers…</LoadingStatus>
        ) : (
          <div className="provider-unchecked">
            <span className="settings-secondary">The providers have not been checked yet.</span>
            <Button onClick={discover}>Check providers</Button>
          </div>
        )
      ) : (
        <div className="provider-layout">
          <SelectableList
            label="Providers"
            items={providers}
            getId={(status) => status.provider}
            selectedId={selected?.provider}
            onSelect={(id) => {
              setChosen(providers.find((status) => status.provider === id)?.provider);
            }}
            renderItem={(status) => {
              const checking = checks.checking.has(status.provider);
              const name = providerNames[status.provider];
              return (
                <span className="provider-row">
                  <span className="provider-dot" data-state={rowDot(status, checking)} aria-hidden="true" />
                  <span className="provider-row-text">
                    <b>{name}</b>
                    <RowSummary status={status} checking={checking} />
                  </span>
                  <Switch
                    label={`Use ${name}`}
                    checked={settings[status.provider]?.enabled ?? status.enabled}
                    disabled={settings[status.provider] === undefined || saving === status.provider}
                    onChange={(enabled) => {
                      void toggle(status, enabled);
                    }}
                  />
                </span>
              );
            }}
          />
          {selected !== undefined && (
            <ProviderDetails
              key={selected.provider}
              status={selected}
              settings={settings[selected.provider]}
              checking={checks.checking.has(selected.provider)}
              outcome={checks.outcomes.get(selected.provider)}
              onCheck={() => {
                checks.check(selected.provider);
              }}
              onSave={(next) => saveProgram(selected, next)}
              signInFailure={signIns.failures.get(selected.provider)}
              {...(selected.sign_in_support.in_app
                ? {
                    signInActions: {
                      inProgress: signIns.waiting.has(selected.provider),
                      signIn: () => {
                        signIns.signIn(selected.provider);
                      },
                      signOut: () => {
                        signIns.signOut(selected.provider);
                      },
                      cancel: () => {
                        signIns.cancel(selected.provider);
                      },
                    },
                  }
                : {})}
            />
          )}
        </div>
      )}
    </SettingsPage>
  );
}
