import { type ReactElement, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { InlineNotice, Switch } from "../../components";
import type { CollaborationFailure, CollaborationPhase, CollaborationState } from "../../generated/bindings";
import { collaborationState, setCollaborationEnabled } from "../../ipc/collaboration";
import { describeFailure, hasHost } from "../../ipc/host";
import { SettingsRow } from "./SettingsRow";

const failures: Record<CollaborationFailure, string> = {
  MissingStoredState: "The saved collaboration setting is missing. Collaboration is off. Repair or restore local data before enabling it.",
  InvalidStoredState: "The saved collaboration setting is invalid. Collaboration is off. Repair or restore local data before enabling it.",
  PreferenceWrite: "The collaboration setting could not be saved. Collaboration is off for this process. Retry the change before restarting.",
  GenerationExhausted: "The collaboration generation is exhausted. Collaboration is off. Repair local data before enabling it.",
  ComponentShutdown: "Collaboration networking is closed, but session shutdown could not be saved. Retry before starting another session.",
};

function phaseLabel(phase: CollaborationPhase): string {
  if (typeof phase === "object") return "Off";
  switch (phase) {
    case "Disabled": return "Off";
    case "EnabledIdle": return "Ready";
    case "Active": return "Active";
    case "ShuttingDown": return "Turning off";
  }
}

/** General's built-in capability switch. Its snapshot comes from the core independently of
 * provider settings; a failed persistence result keeps the displayed switch off. */
export function CollaborationSettings(): ReactElement {
  const [state, setState] = useState<CollaborationState | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const revision = useEntityRevision(entityKeys.collaboration);
  const request = useRef(0);

  useEffect(() => {
    if (!hasHost()) return;
    const current = ++request.current;
    collaborationState().then((value) => {
      if (current !== request.current) return;
      setState(value);
      setFailure(null);
    }).catch((error: unknown) => {
      if (current === request.current) setFailure(describeFailure(error));
    });
    return () => { ++request.current; };
  }, [revision]);

  async function choose(enabled: boolean): Promise<void> {
    const current = ++request.current;
    setBusy(true);
    setSaved(false);
    try {
      const value = await setCollaborationEnabled(enabled);
      if (current === request.current) {
        setState(value);
        setFailure(null);
        setSaved(typeof value.phase === "string" && value.phase !== "ShuttingDown");
      }
    } catch (error: unknown) {
      if (current === request.current) setFailure(describeFailure(error));
    } finally {
      setBusy(false);
    }
  }

  const enabled = state?.phase === "EnabledIdle" || state?.phase === "Active";
  const stateFailure = state !== null && typeof state.phase === "object" ? failures[state.phase.Failed] : null;

  return (
    <>
      <div className="settings-heading"><h3>Collaboration</h3></div>
      <SettingsRow
        label="Enable collaboration"
        tag={state === null ? "Unavailable" : phaseLabel(state.phase)}
        info={{ title: "About collaboration", details: "Enabling collaboration makes Share and Join available when session controls are delivered. It starts no session or network activity. Turning it off ends hosting, leaves joined sessions and stops discovery and reconnects. Copies, history, drafts and device identity are kept. Enabling it again never restarts a session. An agent is not required." }}
        status={busy ? { kind: "writing" } : saved ? { kind: "saved" } : { kind: "idle" }}
      >
        <Switch label="Enable collaboration" checked={enabled} disabled={state === null || busy || state.phase === "ShuttingDown"} onChange={(value) => { void choose(value); }} />
      </SettingsRow>
      <div aria-live="polite">
        {stateFailure !== null && <InlineNotice>{stateFailure}</InlineNotice>}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </div>
    </>
  );
}
