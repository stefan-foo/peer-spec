import { type ReactElement, useEffect, useState } from "react";

import { Switch } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { providerWebAccess, saveProviderWebAccess } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The row's label in Settings > Providers (SPEC-026 D6). */
export const webAccessLabel = "Web access";

/** The explanation behind each provider's switch: what it turns off and where the web use is listed. */
const webAccessInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About web access",
    details: "Codex may search the web. Off also turns off Codex apps, which can reach the web.",
  },
  claude: {
    title: "About web access",
    details:
      "Claude Code may search the web and fetch pages. Every query and address is listed in the run's work steps.",
  },
};

/**
 * "Web access" of one provider (SPEC-026 D6): on unless turned off, saved at once and applied from
 * the provider's next turn. Shell commands get no network from this switch.
 */
export function WebAccessRow({ provider }: { provider: ProviderKind }): ReactElement {
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const choice = useSavedChoice<boolean>(async (enabled) => {
    await saveProviderWebAccess(provider, enabled);
  });
  const { load } = choice;
  useEffect(() => {
    let current = true;
    providerWebAccess(provider).then(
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
      label={webAccessLabel}
      info={webAccessInfo[provider]}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      <Switch
        label={webAccessLabel}
        checked={choice.value === true}
        disabled={choice.busy}
        onChange={choice.choose}
      />
    </SettingsRow>
  );
}
