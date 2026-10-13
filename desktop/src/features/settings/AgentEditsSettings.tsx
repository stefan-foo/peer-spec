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
import { modeChoices } from "../editing/editingModel";
import { conflictChoices, conflictInfo } from "./agentEdits";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

const approvalInfo = {
  title: "About auto-accept",
  details:
    "Agent requests apply completed edits to existing specification files without an Accept step. This switch saves immediately as the app default for new requests; each specification can choose its own in its Discussions menu. Ask stays read-only. Changed target files require review unless the request separately opted into clean merging or bounded reconciliation; source history and recovery evidence are retained.",
};

const defaultModeInfo = {
  title: "About the default agent mode",
  details:
    "New specifications start in this mode. Separate sessions can edit at the same time or in order; One session queues Ask and Edit in one context. A specification can choose its own mode.",
};

/**
 * The Edits section of the Agent page: how agent edits are approved and how new specifications run
 * them by default (REQ-094.5). Every control is a choice that saves when it changes. The approval
 * default is its own file; every other control is one field of the core's `EditingOptions`, which
 * the core replaces as a whole, so each change reads the saved options, changes its field and saves
 * the result (re-read at each change, and when the page opens). A specification's own mode and
 * approval are never shown here (REQ-094.6); the Discussions menu holds them. The Single worker
 * context options are not offered in the desktop app.
 */
export function AgentEditsSettings(): ReactElement {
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
  const defaultMode = useSavedChoice<EditingMode>(async (mode) => {
    await updateEditingOptions((saved) => ({ ...saved, default_mode: mode }));
  });
  const loadApproval = approval.load;
  const loadConflict = conflict.load;
  const loadDefaultMode = defaultMode.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    Promise.all([agentEditPreferences(), editingOptions()])
      .then(([preferences, options]) => {
        if (!current) return;
        setLoadFailure(null);
        loadApproval(preferences.automatically_apply);
        loadConflict(options.conflict_policy);
        loadDefaultMode(options.default_mode);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadApproval, loadConflict, loadDefaultMode]);

  return (
    <SettingsSection title="Edits" description="How agent changes are approved and applied.">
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
          label="Auto-accept agent changes"
          info={approvalInfo}
          status={approval.status}
          onRetry={approval.retry}
        >
          <Switch
            label="Auto-accept agent changes"
            checked={approval.value}
            disabled={approval.busy}
            onChange={approval.choose}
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
      {defaultMode.value !== null && (
        <SettingsRow
          label="Default for new specifications"
          info={defaultModeInfo}
          status={defaultMode.status}
          onRetry={defaultMode.retry}
        >
          <PopUpButton<EditingMode>
            label="Default for new specifications"
            options={modeChoices}
            value={defaultMode.value}
            disabled={defaultMode.busy}
            onChange={defaultMode.choose}
          />
        </SettingsRow>
      )}
    </SettingsSection>
  );
}
