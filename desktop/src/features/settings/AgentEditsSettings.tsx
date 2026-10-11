import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, PopUpButton, Switch } from "../../components";
import type { ConflictPolicy, EditingMode } from "../../generated/bindings";
import {
  agentEditPreferences,
  editingOptions,
  saveAgentEditPreferences,
  updateEditingOptions,
} from "../../ipc/editing";
import { describeFailure, hasHost } from "../../ipc/host";
import { SpecificationAgentMode } from "../editing/SpecificationAgentMode";
import { modeChoices } from "../editing/editingModel";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import { conflictChoices, conflictInfo } from "./agentEdits";
import { useSavedChoice } from "./savedChoice";
import { SettingsPage } from "./SettingsPage";
import { SettingsRow } from "./SettingsRow";

const approvalInfo = {
  title: "About automatic agent edits",
  details:
    "Agent requests apply completed edits to existing specification files without an Accept step. This switch saves immediately as the default for new requests. Each session can choose its own approval beside the model selector. Ask stays read-only. Changed target files require review unless the request separately opted into clean merging or bounded reconciliation; source history and recovery evidence are retained.",
};

const defaultModeInfo = {
  title: "About the default agent mode",
  details:
    "New specifications start in this mode. Separate sessions can edit at the same time or in order; One session queues Ask and Edit in one context. A specification can choose its own mode.",
};

/**
 * The Agent edits page: how agent edits are approved and how specifications run them by default.
 * Every control is a choice that saves when it changes. The approval default is its own file; every
 * other control is one field of the core's `EditingOptions`, which the core replaces as a whole, so
 * each change reads the saved options, changes its field and saves the result (re-read at each
 * change, and when the page opens). The specification shown in the window has its
 * own agent mode on top, the control the Activity popover shares.
 */
export function AgentEditsSettings({ selected }: { selected: SelectedEntry | null }): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window saved the approval default or the editing options.
  const settingsRevision = useSettingsRevision("AgentEdits");

  const approval = useSavedChoice<boolean>(async (automaticallyApply) => {
    await saveAgentEditPreferences({ automatically_apply: automaticallyApply });
  });
  const conflict = useSavedChoice<ConflictPolicy>(async (policy) => {
    await updateEditingOptions((saved) => ({ ...saved, conflict_policy: policy }));
  });
  const loadApproval = approval.load;
  const loadConflict = conflict.load;
  const mode = useSavedChoice<EditingMode>(async (defaultMode) => {
    await updateEditingOptions((saved) => ({ ...saved, default_mode: defaultMode }));
  });
  const loadMode = mode.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    Promise.all([agentEditPreferences(), editingOptions()])
      .then(([preferences, options]) => {
        if (!current) return;
        setLoadFailure(null);
        loadApproval(preferences.automatically_apply);
        loadConflict(options.conflict_policy);
        loadMode(options.default_mode);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadApproval, loadConflict, loadMode]);

  return (
    <SettingsPage title="Agent edits">
      <SpecificationAgentMode selected={selected} />
      <hr className="settings-rule" />

      <div className="settings-heading">
        <h3>Defaults</h3>
      </div>
      {loadFailure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{loadFailure}</InlineNotice>
          <Button
            onClick={() => {
              setRetries((count) => count + 1);
            }}
          >
            Retry
          </Button>
        </div>
      )}
      {approval.value !== null && (
        <SettingsRow
          label="Auto-approve agent changes"
          info={approvalInfo}
          status={approval.status}
          onRetry={approval.retry}
        >
          <Switch
            label="Auto-approve agent changes"
            checked={approval.value}
            disabled={approval.busy}
            onChange={approval.choose}
          />
        </SettingsRow>
      )}
      {mode.value !== null && (
        <SettingsRow
          label="Agent mode for new specifications"
          info={defaultModeInfo}
          status={mode.status}
          onRetry={mode.retry}
        >
          <PopUpButton<EditingMode>
            label="Agent mode for new specifications"
            options={modeChoices}
            value={mode.value}
            disabled={mode.busy}
            onChange={mode.choose}
          />
        </SettingsRow>
      )}
      {conflict.value !== null && (
        <SettingsRow
          label="Conflict handling"
          info={conflictInfo}
          status={conflict.status}
          onRetry={conflict.retry}
        >
          <PopUpButton<ConflictPolicy>
            label="Conflict handling"
            options={conflictChoices}
            value={conflict.value}
            disabled={conflict.busy}
            onChange={conflict.choose}
          />
        </SettingsRow>
      )}
    </SettingsPage>
  );
}
