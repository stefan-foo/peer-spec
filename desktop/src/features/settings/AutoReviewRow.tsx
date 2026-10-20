import { type ReactElement, useEffect, useState } from "react";

import { Switch } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { providerAutoReview, saveProviderAutoReview } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The row's label in Settings > Providers. */
export const autoReviewLabel = "Auto review";

/** The explanation behind each provider's switch: who decides an action outside the allowed rules first. */
const autoReviewInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About auto review",
    details:
      "Off: an action outside Codex's sandbox, such as a command that needs the network while Web access is off or a write outside the private copy, asks you in the discussion to Allow or Deny. On: Codex's own reviewer subagent decides first, and anything it can't decide still asks you.",
  },
  claude: {
    title: "About auto review",
    details:
      "Off: an action outside the allowed rules asks you in the discussion to Allow or Deny. On: Claude Code's auto mode decides first, and anything it can't decide still asks you. It never changes the specification directly; edits still go through proposals. If the account's model doesn't offer auto mode, the turn stops with a message to turn this off.",
  },
};

/**
 * "Auto review" of one provider: off unless turned on, saved at once and applied from the
 * provider's next turn. On, the provider's own reviewer decides actions outside the allowed rules
 * first; what it cannot decide, and every such action when off, asks the person.
 */
export function AutoReviewRow({ provider }: { provider: ProviderKind }): ReactElement {
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const choice = useSavedChoice<boolean>(async (enabled) => {
    await saveProviderAutoReview(provider, enabled);
  });
  const { load } = choice;
  useEffect(() => {
    let current = true;
    providerAutoReview(provider).then(
      (enabled) => {
        if (current) load(enabled);
      },
      (error: unknown) => {
        if (current) setReadFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [provider, load]);

  return (
    <SettingsRow
      label={autoReviewLabel}
      info={autoReviewInfo[provider]}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      <Switch
        label={autoReviewLabel}
        checked={choice.value === true}
        disabled={choice.busy}
        onChange={choice.choose}
      />
    </SettingsRow>
  );
}
