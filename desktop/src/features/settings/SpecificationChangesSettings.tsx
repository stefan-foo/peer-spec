import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, Icon, InlineNotice, PopUpButton } from "../../components";
import type { SpecificationChanges } from "../../generated/bindings";
import { defaultSpecificationChanges, saveDefaultSpecificationChanges } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { specificationChangesChoice, specificationChangesChoices } from "./accessChoices";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/** The row's label, which the Settings search matches. */
export const specificationChangesLabel = "Specification changes";

/**
 * What a discussion that does not choose its own does with the agent's changes of a specification:
 * the same two choices as the composer's Access menu. Saved when it changes; a discussion's own
 * choice wins, and Full access always applies directly.
 */
export function SpecificationChangesSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window changed the default.
  const settingsRevision = useSettingsRevision("Agent");
  const changes = useSavedChoice<SpecificationChanges>(async (value) => {
    await saveDefaultSpecificationChanges(value);
  });
  const loadChanges = changes.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    defaultSpecificationChanges()
      .then((value) => {
        if (!current) return;
        setLoadFailure(null);
        loadChanges(value);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadChanges]);

  return (
    <SettingsSection title="Discussions">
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
      {changes.value !== null && (
        <SettingsRow label={specificationChangesLabel} status={changes.status} onRetry={changes.retry}>
          <span className="settings-access-choice">
            <Icon name={specificationChangesChoice(changes.value).icon} size={14} />
            <PopUpButton<SpecificationChanges>
              label={specificationChangesLabel}
              options={specificationChangesChoices}
              value={changes.value}
              disabled={changes.busy}
              onChange={changes.choose}
            />
          </span>
        </SettingsRow>
      )}
    </SettingsSection>
  );
}
