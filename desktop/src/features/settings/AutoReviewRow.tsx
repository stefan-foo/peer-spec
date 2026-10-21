import type { ReactElement } from "react";

import type { ProviderKind } from "../../generated/bindings";
import { providerAutoReview, saveProviderAutoReview } from "../../ipc/agentSettings";
import { ProviderSwitchRow } from "./ProviderSwitchRow";

/** The row's label in Settings > Providers. */
export const autoReviewLabel = "Auto review";

/** The explanation behind each provider's switch: who decides an action outside the allowed rules first. */
const autoReviewInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  opencode: {
    title: "Automatic review unavailable",
    details: "OpenCode has no automatic approval reviewer. Each command requires your approval.",
  },
  codex: {
    title: "About auto review",
    details:
      "Off: an action outside Codex's sandbox, such as a command that needs the network while Web access is off or a write outside the private copy, asks you in the discussion to Allow or Deny. On: Codex's own reviewer subagent decides instead of you.",
  },
  claude: {
    title: "About auto review",
    details:
      "Off: an action outside the allowed rules asks you in the discussion to Allow or Deny. On: Claude Code's auto mode decides instead, and a request it still sends asks you. It never changes the specification directly; edits still go through proposals. If the account's model doesn't offer auto mode, the turn stops with a message to turn this off.",
  },
};

/**
 * "Auto review" of one provider: off unless turned on, saved at once and applied from the
 * provider's next turn. On, the provider's own reviewer decides actions outside the allowed rules
 * instead (Claude Code may still send a request, which asks the person); off, every such action asks the person.
 */
export function AutoReviewRow({ provider }: { provider: ProviderKind }): ReactElement {
  return (
    <ProviderSwitchRow
      provider={provider}
      label={autoReviewLabel}
      info={autoReviewInfo[provider]}
      read={providerAutoReview}
      save={saveProviderAutoReview}
    />
  );
}
