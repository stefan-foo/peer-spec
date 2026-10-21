import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { providerWebAccess, saveProviderWebAccess } from "../../ipc/agentSettings";
import { ProviderSwitchRow } from "./ProviderSwitchRow";

/** The row's label in Settings > Providers (SPEC-026 D6). */
export const webAccessLabel = "Web access";

/** The explanation behind each provider's switch: what it turns off and where the web use is listed. */
const webAccessInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About web access",
    details:
      "Codex may search the web, and its commands may use the network (for example git or glab). Off also turns off Codex apps, which can reach the web.",
  },
  claude: {
    title: "About web access",
    details:
      "Claude Code may search the web and fetch pages, and its commands may use the network. Every query and address is listed in the run's work steps.",
  },
  opencode: {
    title: "About web access",
    details:
      "Allow OpenCode's web search and fetch tools. Commands always ask for approval and run without a sandbox; this switch cannot block network access by an approved command.",
  },
};

/**
 * "Web access" of one provider (SPEC-026 D6): on unless turned off, saved at once and applied from
 * the provider's next turn. It also decides whether the provider's commands may use the network;
 * off, they have none.
 */
export function WebAccessRow({ provider }: { provider: ProviderKind }): ReactElement {
  return (
    <ProviderSwitchRow
      provider={provider}
      label={webAccessLabel}
      info={webAccessInfo[provider]}
      read={providerWebAccess}
      save={saveProviderWebAccess}
    />
  );
}
