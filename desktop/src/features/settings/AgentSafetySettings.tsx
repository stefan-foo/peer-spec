import type { ReactElement } from "react";

import { DefaultModelReason, IntegrationSwitchRow } from "./IntegrationSwitchRow";
import { SettingsPage } from "./SettingsPage";
import { SettingsRow } from "./SettingsRow";

/** Every switch applies to new agent contexts; a running context keeps what it started with. */
const appliesToNewContexts =
  "The switch saves immediately and applies to new agent contexts. Running contexts keep their existing capabilities.";

const mcpInfo = {
  title: "About MCP servers",
  details: `Use servers configured directly in Codex. ${appliesToNewContexts}`,
};
const pluginsInfo = {
  title: "About plugins",
  details: `Use installed plugins and their capabilities. ${appliesToNewContexts}`,
};
const skillsInfo = {
  title: "About skills",
  details: `Include the Codex skills catalog for this session. ${appliesToNewContexts}`,
};
const webSearchInfo = {
  title: "About web search",
  details:
    "Peer Spec adds no switch for web search. Codex searches the web when your own Codex configuration allows it.",
};

/**
 * The Agent safety page: what the agent may use beyond reading and proposing. The integrations are
 * the saved provider selection's switches; web search follows the person's Codex configuration
 * (D19). The containment details appear here once the core reports them (a later slice), so this
 * page shows no protection state of its own.
 */
export function AgentSafetySettings(): ReactElement {
  return (
    <SettingsPage title="Agent safety">
      <div className="settings-heading">
        <h3>Integrations</h3>
      </div>
      <DefaultModelReason />
      <IntegrationSwitchRow
        label="MCP servers"
        field="mcp_servers_enabled"
        info={mcpInfo}
        runsOutsideSandbox
      />
      <IntegrationSwitchRow label="Plugins" field="plugins_enabled" info={pluginsInfo} runsOutsideSandbox />
      <IntegrationSwitchRow label="Skills" field="skills_enabled" info={skillsInfo} />
      <SettingsRow label="Web search" info={webSearchInfo}>
        <span className="settings-secondary">Follows your Codex configuration</span>
      </SettingsRow>
      <hr className="settings-rule" />
      <div className="settings-heading">
        <h3>Containment</h3>
      </div>
      <p className="settings-caption">Protection details appear here after the enforcement check has run.</p>
    </SettingsPage>
  );
}
