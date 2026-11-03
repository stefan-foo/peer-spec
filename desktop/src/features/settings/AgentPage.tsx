import type { ReactElement } from "react";

import { AgentAccessSettings } from "./AgentAccessSettings";
import { AgentInstructionsSettings } from "./AgentInstructionsSettings";
import { AgentTalkSettings } from "./AgentTalkSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (SPEC-021 D1, SPEC-035 D1, D11): only what every provider shares, the access new
 * discussions start with, the instructions sent ahead of every message, and what other people may
 * do with your agent. Provider connection is Providers and the model choices are Models.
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
