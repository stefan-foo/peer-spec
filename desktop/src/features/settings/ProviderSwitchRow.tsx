import { type ReactElement, useEffect, useState } from "react";

import { Switch } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/**
 * One saved on/off setting of `provider`: read once with `read`, saved at once with `save`. A failed
 * read shows in the row's status and keeps the switch unset; a failed save offers a retry.
 */
export function ProviderSwitchRow({
  provider,
  label,
  info,
  read,
  save,
}: {
  provider: ProviderKind;
  label: string;
  info: { title: string; details: string };
  read: (provider: ProviderKind) => Promise<boolean>;
  save: (provider: ProviderKind, enabled: boolean) => Promise<unknown>;
}): ReactElement {
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const choice = useSavedChoice<boolean>(async (enabled) => {
    await save(provider, enabled);
  });
  const { load } = choice;
  useEffect(() => {
    let current = true;
    read(provider).then(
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
  }, [provider, read, load]);

  return (
    <SettingsRow
      label={label}
      info={info}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      <Switch label={label} checked={choice.value === true} disabled={choice.busy} onChange={choice.choose} />
    </SettingsRow>
  );
}
