import type { ReactElement } from "react";

import { AgentEditsSettings } from "./AgentEditsSettings";
import { AgentTalkSettings } from "./AgentTalkSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (SPEC-021 D1): only what every provider shares, the edits defaults and what other
 * people may do with your agent. Provider connection is Providers and the model choices are Models;
 * Prompts is its own item under Agent because its editor keeps a draft.
 */
export function AgentPage(): ReactElement {
  return (
    <SettingsPage title="Agent">
      <AgentEditsSettings />
      <AgentTalkSettings />
    </SettingsPage>
  );
}
