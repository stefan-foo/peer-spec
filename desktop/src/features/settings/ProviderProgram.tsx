import { type ReactElement, useState } from "react";

import { Button, InfoButton, InlineNotice } from "../../components";
import type { ProviderProgram as ProgramSettings, ProviderStatus } from "../../generated/bindings";
import { chooseProgramFile } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { DetailRow } from "./DetailRow";
import { GuardedButton } from "./GuardedButton";
import { PathText } from "./PathText";
import { executableInfo, providerProgramName } from "./providerState";

/** Props of {@link ProviderProgram}. */
export interface ProviderProgramProps {
  status: ProviderStatus;
  /** The saved settings; `undefined` while they are read. */
  settings: ProgramSettings | undefined;
  /** This provider is being checked, so the program is being looked for. */
  checking: boolean;
  /** Saves the settings; rejects when the save fails. */
  onSave: (next: ProgramSettings) => Promise<void>;
  /** Checks this provider again, which is how Find looks for the program. */
  onFind: () => void;
}

/**
 * The Program and Version rows of a provider's details: the executable that was found or chosen,
 * and, behind "Change program", Find, Choose… (the native file dialog) and Reset to automatic.
 * PeerSpec keeps the core's validation of the chosen path (absolute, size limit) and its lazy
 * verification: a saved path is only read when the provider is checked.
 */
export function ProviderProgram({
  status,
  settings,
  checking,
  onSave,
  onFind,
}: ProviderProgramProps): ReactElement {
  const name = status.display_name;
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const save = async (next: ProgramSettings): Promise<void> => {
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
      const chosen = await chooseProgramFile(`Choose the ${providerProgramName(status.provider)} executable`);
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

  return (
    <>
      <DetailRow
        label="Program"
        value={
          <>
            {found ? (
              <PathText path={shownPath} />
            ) : (
              <span className="settings-secondary">
                {!enabled ? "Not checked while off" : checking ? "Looking…" : "Not found"}
              </span>
            )}
            <InfoButton title={`About the ${providerProgramName(status.provider)} program`} details={executableInfo[status.provider]} />
          </>
        }
        actions={
          found && <span className="settings-secondary">{chosenPath === null ? "Automatic" : "Chosen"}</span>
        }
      />
      <details className="settings-details provider-change-program" open={enabled && !found}>
        <summary>Change program</summary>
        <div className="provider-detail-buttons">
          <GuardedButton
            size="small"
            disabled={busy || checking}
            refusal={enabled ? null : `Turn on ${name} to look for its program`}
            onClick={onFind}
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
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </>
  );
}
