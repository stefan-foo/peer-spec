import type { ReactElement } from "react";

import { AgentEditsSettings } from "./AgentEditsSettings";
import { AgentSafetySettings } from "./AgentSafetySettings";
import { AgentSettings } from "./AgentSettings";
import { AgentTalkSettings } from "./AgentTalkSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (REQ-094.2): the providers, the default models and the models table, the
 * edits defaults, what other people may do with your agent and safety, in one scrolling page. The interface names the provider only here (D8).
 */
export function AgentPage(): ReactElement {
  return (
    <SettingsPage title="Agent">
      <AgentSettings />
      <AgentEditsSettings />
      <AgentTalkSettings />
      <AgentSafetySettings />
    </SettingsPage>
  );
}
