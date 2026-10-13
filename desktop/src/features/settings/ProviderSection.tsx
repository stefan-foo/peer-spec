import { type ReactElement, type ReactNode, useCallback, useState } from "react";

import { Button, InfoButton, InlineNotice, Switch } from "../../components";
import { pluralize } from "../../components/pluralize";
import type { ProviderKind, ProviderStatus } from "../../generated/bindings";
import { chooseProgramFile } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { PathText } from "./PathText";
import { installStateView, providerNames, stateLine } from "./providerState";

/** The part of a provider's saved settings every provider shares (Codex and Claude Code). */
export interface ProviderSettingsValue {
  enabled: boolean;
  /** The executable the person chose; `null` finds it automatically. */
  executable_path: string | null;
}

/** Props of {@link ProviderSection}. */
export interface ProviderSectionProps {
  provider: ProviderKind;
  /** The saved settings; `null` while they are read. */
  settings: ProviderSettingsValue | null;
  /** The installation as the last discovery found it; `undefined` before one settled. */
  status: ProviderStatus | undefined;
  /** A discovery is running, so the state is being checked. */
  checking: boolean;
  /** The display names of the models this provider offers in the composer. */
  modelNames: readonly string[];
  /** Saves the settings, then checks again; rejects when the save fails. */
  onSave: (next: ProviderSettingsValue) => Promise<void>;
  /** Checks the installation again (a discovery of every provider). */
  onCheck: () => void;
  /** Provider-specific notices, shown with the sign-in guidance. */
  children?: ReactNode;
}

const executableInfo: Readonly<Record<ProviderKind, string>> = {
  Codex:
    "Peer Spec starts Codex without a shell and uses the first of these that starts as a native program: the path you chose, the Codex install directory variable, the operating system's official installer locations, the PATH, then known package layouts. Launcher scripts are never run.",
  ClaudeCode:
    "Peer Spec starts Claude Code without a shell and uses the path you chose, else the native installer's location, the PATH, then known package links. Launcher scripts are never run. Peer Spec never reads or stores your Claude account.",
};

/**
 * One provider on the Agent page, presented the same way for every provider: one line with a
 * state dot, the name, the state (Ready, Not installed, Not signed in, Too old, Off) with its
 * version, the number of models, its program, Check and the on switch; while it is on, a
 * disclosure holds the executable's actions (found automatically, or chosen with the native file
 * dialog and reset to automatic) and the models it offers; and, when it cannot run turns, what
 * resolves that stays visible. Turning it off hides its models everywhere and starts nothing (SPEC-010 E14).
 * Credentials are never collected: sign-in happens in the provider itself.
 */
export function ProviderSection({
  provider,
  settings,
  status,
  checking,
  modelNames,
  onSave,
  onCheck,
  children,
}: ProviderSectionProps): ReactElement {
  const name = providerNames[provider];
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [findAsked, setFindAsked] = useState(false);

  const save = useCallback(
    async (next: ProviderSettingsValue): Promise<void> => {
      setFailure(null);
      setSaving(true);
      try {
        await onSave(next);
      } catch (error: unknown) {
        setFailure(describeFailure(error));
      } finally {
        setSaving(false);
      }
    },
    [onSave],
  );

  const choose = async (): Promise<void> => {
    if (settings === null) return;
    try {
      const chosen = await chooseProgramFile(`Choose the ${name} program`);
      if (chosen !== null) await save({ ...settings, executable_path: chosen });
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    }
  };

  const enabled = settings?.enabled ?? false;
  const line = stateLine(status, checking && enabled);
  const view = status !== undefined && enabled ? installStateView(provider, status.state) : null;
  const chosenPath = settings?.executable_path ?? null;
  const shownPath = chosenPath ?? status?.executable_path ?? null;
  const busy = saving || settings === null;
  const found = shownPath !== null && shownPath !== "";
  const dot = !enabled || checking ? undefined : line.unavailable ? "unavailable" : "ready";

  // Find asks every provider to be checked again; a check that ends without a program says so.
  const findFailed = findAsked && !checking && !found && enabled;

  return (
    <section className="agent-provider" aria-label={name}>
      <div className="agent-provider-line">
        <span className="agent-provider-dot" data-state={dot} aria-hidden="true" />
        <span className="agent-provider-name">{name}</span>
        <span
          className="agent-provider-state"
          data-state={line.unavailable && enabled ? "unavailable" : undefined}
        >
          {enabled ? line.text : "Off"}
        </span>
        {enabled && modelNames.length > 0 && (
          <span className="agent-provider-state">{pluralize(modelNames.length, "model")}</span>
        )}
        <span className="agent-provider-path">{enabled && found && <PathText path={shownPath} />}</span>
        {enabled && (
          <Button size="small" disabled={checking} onClick={onCheck}>
            Check
          </Button>
        )}
        <Switch
          label={`Use ${name}`}
          checked={enabled}
          disabled={busy}
          onChange={(checked) => {
            if (settings !== null) void save({ ...settings, enabled: checked });
          }}
        />
      </div>
      {enabled && (
        <>
          <details className="settings-details agent-provider-more">
            <summary>Program and models</summary>
            <div className="agent-provider-detail" data-stacked="true">
              <span className="agent-provider-label">Program</span>
              <span className="agent-provider-value">
                {found ? (
                  <PathText path={shownPath} />
                ) : (
                  <span className="settings-caption">{checking ? "Looking…" : "Not found"}</span>
                )}
              </span>
              <span className="agent-provider-actions">
                {chosenPath !== null ? (
                  <Button
                    size="small"
                    disabled={busy}
                    onClick={() => {
                      if (settings !== null) void save({ ...settings, executable_path: null });
                    }}
                  >
                    Reset to automatic
                  </Button>
                ) : (
                  <Button
                    size="small"
                    disabled={busy || checking}
                    onClick={() => {
                      setFindAsked(true);
                      onCheck();
                    }}
                  >
                    Find
                  </Button>
                )}
                <Button size="small" disabled={busy} onClick={() => void choose()}>
                  Choose…
                </Button>
                <InfoButton title={`About the ${name} program`} details={executableInfo[provider]} />
              </span>
            </div>
            <div className="agent-provider-detail">
              <span className="agent-provider-label">Models</span>
              <span className="agent-provider-value settings-secondary">
                {modelNames.length > 0
                  ? modelNames.join(", ")
                  : checking
                    ? "Loading…"
                    : "None available. Models are listed once the provider is ready."}
              </span>
              <span className="agent-provider-actions">
                <InfoButton
                  title={`About ${name} models`}
                  details={`${name}'s models appear in the composer's model menu while it is on. Turn it off to hide them; saved choices that name them are kept but cannot send.`}
                />
              </span>
            </div>
          </details>
          {findFailed && (
            <InlineNotice title={`${name} program not found`}>
              Peer Spec could not find the {name} program on this computer. Install {name}, or choose the path
              of its program with Choose….
            </InlineNotice>
          )}
          {view?.guidance != null && (
            <InlineNotice severity="warning" title={`${name}: ${view.label.toLowerCase()}`}>
              {view.guidance}
            </InlineNotice>
          )}
        </>
      )}
      {children}
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </section>
  );
}
