import { type ReactElement, useEffect } from "react";

import { Button, InlineNotice, PopUpButton } from "../../components";
import type { AgentTalkPolicy } from "../../generated/bindings";
import { setAgentTalkPolicy } from "../../ipc/agentSettings";
import { talkPolicyChoices, talkPolicyInfo } from "./agentTalk";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";
import { useAgentTalkSettings } from "./useAgentTalk";

/**
 * The "Other people" section of the Agent page: whether another person's message for your agent
 * waits for your approval or runs on receipt (SPEC-018 REQ-115.3, .4). It saves when changed. A
 * person's own choice is on their card, not here.
 */
export function AgentTalkSettings(): ReactElement {
  const talk = useAgentTalkSettings();
  const policy = useSavedChoice<AgentTalkPolicy>(async (next) => {
    await setAgentTalkPolicy(next);
  });
  const loadPolicy = policy.load;
  const saved = talk.settings?.policy;
  useEffect(() => {
    if (saved !== undefined) loadPolicy(saved);
  }, [saved, loadPolicy]);

  return (
    <SettingsSection
      title="Other people"
      description="How other people can use your agent in shared discussions."
    >
      {talk.failure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{talk.failure}</InlineNotice>
          <Button onClick={talk.reload}>Retry</Button>
        </div>
      )}
      {policy.value !== null && (
        <SettingsRow
          label="Let others talk to my agent"
          info={talkPolicyInfo}
          status={policy.status}
          onRetry={policy.retry}
        >
          <PopUpButton<AgentTalkPolicy>
            label="Let others talk to my agent"
            options={talkPolicyChoices}
            value={policy.value}
            disabled={policy.busy}
            onChange={policy.choose}
          />
        </SettingsRow>
      )}
    </SettingsSection>
  );
}
