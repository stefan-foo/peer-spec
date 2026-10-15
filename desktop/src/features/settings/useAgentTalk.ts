import { useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { AgentTalkSettings } from "../../generated/bindings";
import { agentTalkSettings } from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";

/**
 * The saved "Let others talk to my agent" settings (SPEC-018 REQ-115.4), read when the view opens and
 * again whenever any window saves them (`SettingsChanged` for `AgentTalk`). `settings` is `null`
 * until read, and `failure` says why a read failed. Saving is the caller's: it calls the setters of
 * `ipc/agentSettings.ts`, which return the settings as saved.
 */
export function useAgentTalkSettings(): {
  settings: AgentTalkSettings | null;
  failure: string | null;
  reload: () => void;
} {
  const [settings, setSettings] = useState<AgentTalkSettings | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  const revision = useSettingsRevision("AgentTalk");
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    agentTalkSettings().then(
      (saved) => {
        if (!current) return;
        setSettings(saved);
        setFailure(null);
      },
      (error: unknown) => {
        if (current) setFailure(`The agent settings could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [revision, retries]);
  return {
    settings,
    failure,
    reload: () => {
      setRetries((count) => count + 1);
    },
  };
}
