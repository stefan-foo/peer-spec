import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { providerWebAccess, saveProviderWebAccess } from "../../ipc/agentSettings";
import { ProviderSwitchRow } from "./ProviderSwitchRow";

/** The row's label in Settings > Providers (SPEC-026 D6). */
export const webAccessLabel = "Web access";

type WebAccessProvider = Exclude<ProviderKind, "antigravity">;

/** The explanation behind each provider's switch: what it turns off and where the web use is listed. */
const webAccessInfo: Readonly<Record<WebAccessProvider, { title: string; details: string }>> = {
  codex: {
    title: "About web access",
    details:
      "Allow web search and network access for sandboxed commands. Turning this off also disables apps configured in the Codex CLI. Commands outside the sandbox can still use the network.",
  },
  claude: {
    title: "About web access",
    details:
      "Allow web search, page fetches and network access for sandboxed commands. Commands outside the sandbox can still use the network.",
  },
  opencode: {
    title: "About web access",
    details:
      "Allow OpenCode's web search and fetch tools. Commands run without a sandbox; this switch cannot block network access by an approved command.",
  },
};

/**
 * "Web access" of one provider (SPEC-026 D6): on unless turned off, saved at once and applied from
 * the provider's next turn. It also controls network access in provider sandboxes.
 */
export function WebAccessRow({ provider }: { provider: WebAccessProvider }): ReactElement {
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
