import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { ApprovalsRow, approvalsLabel } from "./ApprovalsRow";
import { ClaudeCommandsRow } from "./ClaudeCommandsRow";
import { IntegrationSwitchRow } from "./IntegrationSwitchRow";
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
const skillsInfo = {
  title: "About skills",
  details: `Include the Codex skills catalog for this session. ${appliesToNewContexts}`,
};

/**
 * Codex's own options (SPEC-021 D2): the integrations it may use beyond reading and proposing, each
 * a saved switch that needs no default model, web access (SPEC-026 D6) and approvals. MCP servers and plugins run outside the command sandbox and carry the tag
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
      <WebAccessRow provider="codex" />
      <ApprovalsRow provider="codex" />
    </>
  );
}

/** Claude Code's own options: whether its turns may run commands (SPEC-016 DD-08) use the web (SPEC-026 D6) and who decides actions outside its rules. */
function ClaudeCodeOptions(): ReactElement {
  return (
    <>
      <ClaudeCommandsRow />
      <WebAccessRow provider="claude" />
      <ApprovalsRow provider="claude" />
    </>
  );
}

/** OpenCode has no approval reviewer or command sandbox; its commands ask the person unless approvals are Full access. */
function OpenCodeOptions(): ReactElement {
  return (
    <>
      <DetailRow label="Commands" value={<span className="settings-tag">Not sandboxed</span>} />
      <WebAccessRow provider="opencode" />
      <ApprovalsRow provider="opencode" />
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
    searchTerms: ["MCP servers", "Plugins", "Skills", webAccessLabel, approvalsLabel],
  },
  claude: {
    content: ClaudeCodeOptions,
    searchTerms: ["Allow Claude Code to run commands", "Commands", webAccessLabel, approvalsLabel],
  },
  opencode: {
    content: OpenCodeOptions,
    searchTerms: ["Commands", "Not sandboxed", webAccessLabel, approvalsLabel],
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
