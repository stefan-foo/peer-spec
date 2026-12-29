import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, Switch } from "../../components";
import { secondAgentAllowed, setSecondAgentAllowed } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/** What the search in Settings finds this section by. */
export const secondAgentSearchTerms = ["Second agent", "Allow a second agent"];

/** Whether discussions may have a second agent; off stops every one of them. It saves when changed. */
export function SecondAgentSettings(): ReactElement {
  const [failure, setFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  const revision = useSettingsRevision("SecondAgent");
  const choice = useSavedChoice(setSecondAgentAllowed);
  const { load } = choice;
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    secondAgentAllowed().then(
      (enabled) => {
        if (!current) return;
        load(enabled);
        setFailure(null);
      },
      (error: unknown) => {
        if (current) setFailure(`This setting could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [revision, retries, load]);

  return (
    <SettingsSection title="Second agent">
      {failure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{failure}</InlineNotice>
          <Button
            onClick={() => {
              setRetries((count) => count + 1);
            }}
          >
            Retry
          </Button>
        </div>
      )}
      {choice.value !== null && (
        <SettingsRow label="Allow a second agent" status={choice.status} onRetry={choice.retry}>
          <Switch
            label="Allow a second agent"
            checked={choice.value}
            disabled={choice.busy}
            onChange={choice.choose}
          />
        </SettingsRow>
      )}
    </SettingsSection>
  );
}
