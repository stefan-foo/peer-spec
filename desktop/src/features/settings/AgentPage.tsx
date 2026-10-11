import type { ReactElement } from "react";

import { AgentEditsSettings } from "./AgentEditsSettings";
import { AgentSafetySettings } from "./AgentSafetySettings";
import { AgentSettings } from "./AgentSettings";
import { SettingsPage } from "./SettingsPage";

/**
 * The Agent page (REQ-094.2): the provider, the models with the collapsed Advanced table, the
 * edits defaults and safety, in one scrolling page. The interface names the provider only here (D8).
 */
export function AgentPage(): ReactElement {
  return (
    <SettingsPage title="Agent">
      <AgentSettings />
      <hr className="settings-rule" />
      <AgentEditsSettings />
      <hr className="settings-rule" />
      <AgentSafetySettings />
    </SettingsPage>
  );
}
