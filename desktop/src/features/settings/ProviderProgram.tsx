import { type ReactElement, useState } from "react";

import { Button, InfoButton, InlineNotice } from "../../components";
import type { ProviderKind, ProviderStatus } from "../../generated/bindings";
import { chooseProgramFile } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { DetailRow } from "./DetailRow";
import { GuardedButton } from "./GuardedButton";
import { PathText } from "./PathText";
import { providerNames } from "./providerState";
import type { ProviderSettingsValue } from "./providerSettings";

const executableInfo: Readonly<Record<ProviderKind, string>> = {
  Codex:
    "Peer Spec starts Codex without a shell and uses the first of these that starts as a native program: the path you chose, the Codex install directory variable, the operating system's official installer locations, the PATH, then known package layouts. Launcher scripts are never run.",
  ClaudeCode:
    "Peer Spec starts Claude Code without a shell and uses the path you chose, else the native installer's location, the PATH, then known package links. Launcher scripts are never run. Peer Spec never reads or stores your Claude account.",
};

/** Props of {@link ProviderProgram}. */
export interface ProviderProgramProps {
  status: ProviderStatus;
  /** The saved settings; `undefined` while they are read. */
  settings: ProviderSettingsValue | undefined;
  /** This provider is being checked, so the program is being looked for. */
  checking: boolean;
  /** Saves the settings; rejects when the save fails. */
  onSave: (next: ProviderSettingsValue) => Promise<void>;
  /** Checks this provider again, which is how Find looks for the program. */
  onFind: () => void;
}

/**
 * The Program and Version rows of a provider's details: the executable that was found or chosen,
 * and, behind "Change program", Find, Choose… (the native file dialog) and Reset to automatic.
 * Peer Spec keeps the core's validation of the chosen path (absolute, size limit) and its lazy
 * verification: a saved path is only read when the provider is checked. A check that ends without
 * a program says so.
 */
export function ProviderProgram({
  status,
  settings,
  checking,
  onSave,
  onFind,
}: ProviderProgramProps): ReactElement {
  const name = providerNames[status.provider];
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [findAsked, setFindAsked] = useState(false);

  const save = async (next: ProviderSettingsValue): Promise<void> => {
    setFailure(null);
    setSaving(true);
    try {
      await onSave(next);
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setSaving(false);
    }
  };

  const choose = async (): Promise<void> => {
    if (settings === undefined) return;
    try {
      const chosen = await chooseProgramFile(`Choose the ${name} program`);
      if (chosen !== null) await save({ ...settings, executable_path: chosen });
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    }
  };

  const enabled = status.enabled;
  const chosenPath = settings?.executable_path ?? null;
  const shownPath = chosenPath ?? status.executable_path;
  const found = shownPath !== null && shownPath !== "";
  const busy = saving || settings === undefined;
  // Find checks the provider again; a check that ends without a program says so.
  const findFailed = findAsked && !checking && !found && enabled;

  return (
    <>
      <DetailRow
        label="Program"
        value={
          found ? (
            <PathText path={shownPath} />
          ) : (
            <span className="settings-secondary">
              {!enabled ? "Not checked while off" : checking ? "Looking…" : "Not found"}
            </span>
          )
        }
        actions={
          <>
            {found && (
              <span className="settings-secondary">{chosenPath === null ? "Automatic" : "Chosen"}</span>
            )}
            <InfoButton title={`About the ${name} program`} details={executableInfo[status.provider]} />
          </>
        }
      />
      <details className="settings-details provider-change-program" open={enabled && !found}>
        <summary>Change program</summary>
        <div className="provider-detail-buttons">
          <GuardedButton
            size="small"
            disabled={busy || checking}
            refusal={enabled ? null : `Turn on ${name} to look for its program`}
            onClick={() => {
              setFindAsked(true);
              onFind();
            }}
          >
            Find
          </GuardedButton>
          <Button
            size="small"
            disabled={busy}
            onClick={() => {
              void choose();
            }}
          >
            Choose…
          </Button>
          <GuardedButton
            size="small"
            disabled={busy}
            refusal={chosenPath === null ? "The program is already found automatically" : null}
            onClick={() => {
              if (settings !== undefined) void save({ ...settings, executable_path: null });
            }}
          >
            Reset to automatic
          </GuardedButton>
        </div>
      </details>
      {enabled && (
        <DetailRow
          label="Version"
          value={
            status.version === null ? (
              <span className="settings-secondary">None</span>
            ) : (
              <span>{status.version}</span>
            )
          }
        />
      )}
      {findFailed && (
        <InlineNotice title={`${name} program not found`}>
          Peer Spec could not find the {name} program on this computer. Install {name}, or choose the path of
          its program with Choose….
        </InlineNotice>
      )}
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </>
  );
}
