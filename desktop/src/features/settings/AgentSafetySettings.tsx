import type { ReactElement } from "react";

import { ClaudeCommandsRow } from "./ClaudeCommandsRow";
import { IntegrationSwitchRow } from "./IntegrationSwitchRow";
import { ProtectionStatus } from "./ProtectionStatus";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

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
 * The Safety section of the Agent page: what the agent may use beyond reading and proposing, and the protection
 * new agent contexts get. The integrations are the saved provider switches, which need no default
 * model; web search follows the person's Codex configuration (D19). The protection is the core's
 * `containment_status`, read when the person asks (REQ-057.5), so this page shows no protection
 * state of its own.
 */
export function AgentSafetySettings(): ReactElement {
  return (
    <>
      <SettingsSection title="Safety" description="What the agent may use beyond reading and proposing.">
        <IntegrationSwitchRow
          label="MCP servers"
          field="mcp_servers_enabled"
          info={mcpInfo}
          runsOutsideSandbox
        />
        <IntegrationSwitchRow label="Plugins" field="plugins_enabled" info={pluginsInfo} runsOutsideSandbox />
        <IntegrationSwitchRow label="Skills" field="skills_enabled" info={skillsInfo} />
        <ClaudeCommandsRow />
        <SettingsRow label="Web search" info={webSearchInfo}>
          <span className="settings-secondary">Follows your Codex configuration</span>
        </SettingsRow>
      </SettingsSection>
      <ProtectionStatus />
    </>
  );
}
