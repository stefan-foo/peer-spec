import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { IntegrationSwitchRow } from "./IntegrationSwitchRow";
import { ProviderModeRow, modeSearchTerms } from "./ProviderModeRow";
import { WebAccessRow, webAccessLabel } from "./WebAccessRow";
import { DetailRow } from "./DetailRow";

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

/**
 * Codex's own options (SPEC-021 D2): the integrations it may use beyond reading and proposing, each
 * a saved switch that needs no default model, and web access (SPEC-026 D6). MCP servers and plugins run outside the command sandbox and carry the tag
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
      <IntegrationSwitchRow label="Skills" field="skills_enabled" />
      <WebAccessRow provider="codex" />
      <ProviderModeRow provider="codex" />
    </>
  );
}

/** Claude Code's own options: whether its turns may use the web (SPEC-026 D6) and its default mode. */
function ClaudeCodeOptions(): ReactElement {
  return (
    <>
      <WebAccessRow provider="claude" />
      <ProviderModeRow provider="claude" />
    </>
  );
}

/**
 * OpenCode has no command sandbox; its commands ask the person unless the turn has full access or
 * the discussion allows them. It has no reviewer, so its modes are Ask and Full access.
 */
function OpenCodeOptions(): ReactElement {
  return (
    <>
      <DetailRow label="Commands" value={<span className="settings-tag">Not sandboxed</span>} />
      <WebAccessRow provider="opencode" />
      <ProviderModeRow provider="opencode" />
    </>
  );
}

/** What one provider's details offer besides what every provider shares. */
interface ProviderOptionsDefinition {
  content: () => ReactElement;
  /** The names of its options, which the Settings search matches. */
  searchTerms: readonly string[];
}

/** The one place that maps a provider to the options only it has (SPEC-021 D2). */
const options: Readonly<Record<ProviderKind, ProviderOptionsDefinition>> = {
  codex: {
    content: CodexOptions,
    searchTerms: ["MCP servers", "Plugins", "Skills", webAccessLabel, ...modeSearchTerms],
  },
  claude: {
    content: ClaudeCodeOptions,
    searchTerms: [webAccessLabel, ...modeSearchTerms],
  },
  antigravity: {
    content: () => <DetailRow label="Mode" value="Ask only" />,
    searchTerms: ["Ask only", "Google Antigravity", "Gemini", "agy"],
  },
  opencode: {
    content: OpenCodeOptions,
    searchTerms: ["Commands", "Not sandboxed", webAccessLabel, ...modeSearchTerms],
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
