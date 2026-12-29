import type { ReactElement } from "react";

import { AgentInstructionsSettings } from "./AgentInstructionsSettings";
import { AgentTalkSettings } from "./AgentTalkSettings";
import { SecondAgentSettings } from "./SecondAgentSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (SPEC-021 D1, SPEC-035 D11): only what every provider shares, the default
 * instructions sent ahead of every message, whether discussions may have a second agent, and what
 * other people may do with your agent. Provider connection and each provider's mode are Providers,
 * and the model choices are Models.
 */
export function AgentPage(): ReactElement {
  return (
    <SettingsPage title="Agent">
      <AgentInstructionsSettings />
      <SecondAgentSettings />
      <AgentTalkSettings />
    </SettingsPage>
  );
}
