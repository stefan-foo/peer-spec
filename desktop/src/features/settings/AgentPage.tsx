import type { ReactElement } from "react";

import { AgentAccessSettings } from "./AgentAccessSettings";
import { AgentInstructionsSettings } from "./AgentInstructionsSettings";
import { AgentTalkSettings } from "./AgentTalkSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (SPEC-021 D1, SPEC-035 D11): only what every provider shares, the default
 * specification changes, the instructions sent ahead of every message, and what other people may
 * do with your agent. Provider connection and each provider's mode are Providers, and the model
 * choices are Models.
 */
export function AgentPage(): ReactElement {
  return (
    <SettingsPage title="Agent">
      <AgentAccessSettings />
      <AgentInstructionsSettings />
      <AgentTalkSettings />
    </SettingsPage>
  );
}
