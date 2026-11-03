import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, PopUpButton } from "../../components";
import type { EditingMode } from "../../generated/bindings";
import { editingOptions, updateEditingOptions } from "../../ipc/editing";
import { describeFailure, hasHost } from "../../ipc/host";
import { modeChoices } from "../editing/editingModel";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

const defaultModeInfo = {
  title: "About the default agent mode",
  details:
    "New specifications start in this mode. Separate sessions can edit at the same time or in order; One session queues Ask and Edit in one context. A specification can choose its own mode.",
};

/**
 * The Edits section of the Agent page: how new specifications run agent edits by default
 * (REQ-094.5). The control is one field of the core's `EditingOptions`, which the core replaces as
 * a whole, so a change reads the saved options, changes its field and saves the result (re-read at
 * each change, and when the page opens). A specification's own mode is never shown here
 * (REQ-094.6); the Discussions menu holds it. The Single worker context options are not offered in
 * the desktop app.
 */
export function AgentEditsSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window saved the editing options.
  const settingsRevision = useSettingsRevision("AgentEdits");

  const defaultMode = useSavedChoice<EditingMode>(async (mode) => {
    await updateEditingOptions((saved) => ({ ...saved, default_mode: mode }));
  });
  const loadDefaultMode = defaultMode.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    editingOptions()
      .then((options) => {
        if (!current) return;
        setLoadFailure(null);
        loadDefaultMode(options.default_mode);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadDefaultMode]);

  return (
    <SettingsSection title="Edits" description="How new specifications run agent edits.">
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
      {defaultMode.value !== null && (
        <SettingsRow
          label="Agent mode for new specifications"
          info={defaultModeInfo}
          status={defaultMode.status}
          onRetry={defaultMode.retry}
        >
          <PopUpButton<EditingMode>
            label="Agent mode for new specifications"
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
