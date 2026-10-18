import { useCallback, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { ProviderKind, ProviderProgram } from "../../generated/bindings";
import { providerProgram, saveProviderProgram } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { providerNames } from "./providerState";

/** What {@link useProviderSettings} offers the Providers page. */
export interface ProviderSettings {
  /** The saved program settings of each provider already read; a provider missing from it is still being read. */
  settings: Readonly<Partial<Record<ProviderKind, ProviderProgram>>>;
  /** Why a provider's saved settings could not be read; `null` when they could. */
  failure: string | null;
  /** Saves one provider's program settings; rejects when the save fails, keeping the earlier value. */
  save: (provider: ProviderKind, next: ProviderProgram) => Promise<void>;
}

/**
 * The saved program settings (turned on, executable) of `providers`: read when the page opens and
 * whenever another window saves the Agent settings, and saved one provider at a time; the core
 * keeps the rest of each section. Reading files starts no provider; checking the provider after a
 * save is the caller's.
 */
export function useProviderSettings(providers: readonly ProviderKind[]): ProviderSettings {
  const [settings, setSettings] = useState<ProviderSettings["settings"]>({});
  const [failure, setFailure] = useState<string | null>(null);
  const revision = useSettingsRevision("Agent");
  const listed = providers.join(",");
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    for (const provider of listed === "" ? [] : (listed.split(",") as ProviderKind[])) {
      providerProgram(provider).then(
        (saved) => {
          if (current) setSettings((held) => ({ ...held, [provider]: saved }));
        },
        (error: unknown) => {
          if (current)
            setFailure(
              `The saved ${providerNames[provider]} settings could not be read: ${describeFailure(error)}`,
            );
        },
      );
    }
    return () => {
      current = false;
    };
  }, [listed, revision]);

  const save = useCallback(async (provider: ProviderKind, next: ProviderProgram): Promise<void> => {
    const saved = await saveProviderProgram(provider, next);
    setSettings((held) => ({ ...held, [provider]: saved }));
  }, []);
  return { settings, failure, save };
}
