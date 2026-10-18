import { useCallback, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { ProviderKind } from "../../generated/bindings";
import {
  claudeCodeSettings,
  codexSettings,
  saveClaudeCodeSettings,
  updateCodexSettings,
} from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { providerNames } from "./providerState";

/** The part of a provider's saved settings every provider shares: turned on, and its program. */
export interface ProviderSettingsValue {
  enabled: boolean;
  /** The executable the person chose; `null` finds it automatically. */
  executable_path: string | null;
}

/** How one provider's saved section is read and written; each keeps the rest of its own section. */
interface ProviderSettingsAccess {
  read: () => Promise<ProviderSettingsValue>;
  write: (next: ProviderSettingsValue) => Promise<ProviderSettingsValue>;
}

/** Where each provider keeps its program settings: the one place that maps a provider to its section. */
const access: Readonly<Record<ProviderKind, ProviderSettingsAccess>> = {
  Codex: {
    read: codexSettings,
    write: (next) =>
      updateCodexSettings((saved) => ({
        ...saved,
        enabled: next.enabled,
        executable_path: next.executable_path,
      })),
  },
  ClaudeCode: {
    read: claudeCodeSettings,
    write: async (next) => {
      await saveClaudeCodeSettings(next);
      return next;
    },
  },
};

/** What {@link useProviderSettings} offers the Providers page. */
export interface ProviderSettings {
  /** The saved settings of each provider already read; a provider missing from it is still being read. */
  settings: Readonly<Partial<Record<ProviderKind, ProviderSettingsValue>>>;
  /** Why a provider's saved settings could not be read; `null` when they could. */
  failure: string | null;
  /** Saves one provider's program settings; rejects when the save fails, keeping the earlier value. */
  save: (provider: ProviderKind, next: ProviderSettingsValue) => Promise<void>;
}

/**
 * The saved program settings (turned on, executable) of `providers`: read when the page opens and
 * whenever another window saves the Agent settings, and saved one provider at a time. Reading
 * files starts no provider; checking the provider after a save is the caller's.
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
      access[provider].read().then(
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

  const save = useCallback(async (provider: ProviderKind, next: ProviderSettingsValue): Promise<void> => {
    const saved = await access[provider].write(next);
    setSettings((held) => ({ ...held, [provider]: saved }));
  }, []);
  return { settings, failure, save };
}
