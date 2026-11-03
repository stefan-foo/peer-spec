import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, Icon, InlineNotice, PopUpButton } from "../../components";
import type { Access } from "../../generated/bindings";
import { accessSeed, saveAccessSeed } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { accessChoice, accessChoices } from "./accessChoices";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/**
 * The access new discussions start with (SPEC-035 D2): the same three levels as the composer's
 * Access chip. Full access can be chosen here, and only here does it start new discussions; each
 * discussion then keeps its own choice. The choice is saved when it changes.
 */
export function AgentAccessSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window, or a discussion's composer, changed the seed.
  const settingsRevision = useSettingsRevision("Agent");
  const seed = useSavedChoice<Access>(async (access) => {
    await saveAccessSeed(access);
  });
  const loadSeed = seed.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    accessSeed()
      .then((access) => {
        if (!current) return;
        setLoadFailure(null);
        loadSeed(access);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries, loadSeed]);

  return (
    <SettingsSection title="New discussions">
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
      {seed.value !== null && (
        <SettingsRow label="Access" status={seed.status} onRetry={seed.retry}>
          <span className="settings-access-choice">
            <Icon name={accessChoice(seed.value).icon} size={14} />
            <PopUpButton<Access>
              label="Access"
              options={accessChoices}
              value={seed.value}
              disabled={seed.busy}
              onChange={seed.choose}
            />
          </span>
        </SettingsRow>
      )}
    </SettingsSection>
  );
}
