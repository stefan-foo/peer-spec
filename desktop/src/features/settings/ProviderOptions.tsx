import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { ClaudeCommandsRow } from "./ClaudeCommandsRow";
import { IntegrationSwitchRow } from "./IntegrationSwitchRow";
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
 * Codex's own options (SPEC-021 D2): the integrations it may use beyond reading and proposing, each
 * a saved switch that needs no default model, and web search, which follows the person's Codex
 * configuration (D19). MCP servers and plugins run outside the command sandbox and carry the tag
 * while on.
 */
function CodexOptions(): ReactElement {
  return (
    <>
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
    </>
  );
}

/** Claude Code's own option (SPEC-016 DD-08): whether its turns may run commands. */
function ClaudeCodeOptions(): ReactElement {
  return <ClaudeCommandsRow />;
}

/** What one provider's details offer besides what every provider shares. */
interface ProviderOptionsDefinition {
  content: () => ReactElement;
  /** The names of its options, which the Settings search matches. */
  searchTerms: readonly string[];
}

/** The one place that maps a provider to the options only it has (SPEC-021 D2). */
const options: Readonly<Record<ProviderKind, ProviderOptionsDefinition>> = {
  Codex: {
    content: CodexOptions,
    searchTerms: ["MCP servers", "Plugins", "Skills", "Web search"],
  },
  ClaudeCode: {
    content: ClaudeCodeOptions,
    searchTerms: ["Allow Claude Code to run commands", "Commands"],
  },
};

/** The names of every provider's options, for the Settings search of the Providers section. */
export const providerOptionsSearchTerms: readonly string[] = Object.values(options).flatMap(
  (definition) => definition.searchTerms,
);

/** The names of one provider's options. */
export function optionSearchTerms(provider: ProviderKind): readonly string[] {
  return options[provider].searchTerms;
}

/** The option rows of one provider's details. */
export function ProviderOptions({ provider }: { provider: ProviderKind }): ReactElement {
  const Content = options[provider].content;
  return <Content />;
}
