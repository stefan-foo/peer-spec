import { type ReactElement, useEffect, useState } from "react";

import { Switch } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { providerAutoReview, saveProviderAutoReview } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The row's label in Settings > Providers. */
export const autoReviewLabel = "Auto review";

/** The explanation behind each provider's switch: who reviews an action outside the allowed rules, and what off does. */
const autoReviewInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About auto review",
    details:
      "Actions outside Codex's sandbox, such as a command that needs the network while Web access is off or a write outside the private copy, go to Codex's own reviewer, which approves or denies them. Off: they are refused.",
  },
  claude: {
    title: "About auto review",
    details:
      "Claude Code's auto mode reviews each action outside the allowed rules and allows the safe ones. It never changes the specification directly; edits still go through proposals. Off: they are refused. If the account's model doesn't offer auto mode, the turn stops with a message to turn this off.",
  },
};

/**
 * "Auto review" of one provider: off unless turned on, saved at once and applied from the
 * provider's next turn. On, the provider's own auto mode decides actions outside the allowed rules
 * instead of refusing them.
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
