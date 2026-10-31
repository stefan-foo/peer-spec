import { type ReactElement, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { InlineNotice, Switch } from "../../components";
import type { CollaborationFailure, CollaborationPhase, CollaborationState } from "../../generated/bindings";
import { collaborationState, setCollaborationEnabled } from "../../ipc/collaboration";
import { describeFailure, hasHost } from "../../ipc/host";
import { CollaborationNameRow } from "./CollaborationNameRow";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

const failures: Record<CollaborationFailure, string> = {
  MissingStoredState:
    "The saved collaboration setting is missing. Collaboration is off. Repair or restore local data before enabling it.",
  InvalidStoredState:
    "The saved collaboration setting is invalid. Collaboration is off. Repair or restore local data before enabling it.",
  PreferenceWrite:
    "The collaboration setting could not be saved. Collaboration is off for this process. Retry the change before restarting.",
  GenerationExhausted:
    "The collaboration generation is exhausted. Collaboration is off. Repair local data before enabling it.",
  ComponentShutdown:
    "Collaboration shutdown could not be confirmed. New work is blocked. Retry before starting another session.",
};

/** The tag after the row's label for a state the switch does not show itself; none for off, ready or failed. */
function phaseTag(phase: CollaborationPhase): string | undefined {
  if (typeof phase === "object") return undefined;
  switch (phase) {
    case "Disabled":
    case "EnabledIdle":
      return undefined;
    case "Active":
      return "Active";
    case "ShuttingDown":
      return "Turning off";
  }
}

/** General's built-in capability switch. Its snapshot comes from the core independently of
 * provider settings; a failed persistence result keeps the displayed switch off. */
export function CollaborationSettings(): ReactElement {
  const [state, setState] = useState<CollaborationState | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [commandFailure, setCommandFailure] = useState<string | null>(null);
  const [retryChoice, setRetryChoice] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const revision = useEntityRevision(entityKeys.collaboration);
  const request = useRef(0);
  const writing = useRef(false);

  useEffect(() => {
    if (!hasHost() || busy || writing.current) return;
    const current = ++request.current;
    let active = true;
    collaborationState()
      .then((value) => {
        if (!active || current !== request.current) return;
        setState(value);
        setFailure(null);
      })
      .catch((error: unknown) => {
        if (active && current === request.current) setFailure(describeFailure(error));
      });
    return () => {
      active = false;
    };
  }, [revision, busy]);

  async function choose(enabled: boolean): Promise<void> {
    if (writing.current) return;
    writing.current = true;
    setRetryChoice(enabled);
    ++request.current;
    setBusy(true);
    setSaved(false);
    try {
      const value = await setCollaborationEnabled(enabled);
      setState(value);
      setCommandFailure(null);
      if (typeof value.phase === "string" && value.phase !== "ShuttingDown") setRetryChoice(null);
      setSaved(typeof value.phase === "string" && value.phase !== "ShuttingDown");
    } catch (error: unknown) {
      setCommandFailure(describeFailure(error));
    } finally {
      writing.current = false;
      setBusy(false);
    }
  }

  const enabled = state?.phase === "EnabledIdle" || state?.phase === "Active";
  const stateFailure =
    state !== null && typeof state.phase === "object" ? failures[state.phase.Failed] : null;
  const writeFailure = commandFailure ?? (retryChoice === null ? null : stateFailure);

  return (
    <SettingsSection title="Collaboration" description="Share specifications with people on your network.">
      <SettingsRow
        label="Enable collaboration"
        tag={state === null ? "Unavailable" : phaseTag(state.phase)}
        info={{
          title: "About collaboration",
          details:
            "Enabling collaboration allows local network sessions. It starts no session or network activity. Turning it off ends hosting, leaves joined sessions and stops discovery and reconnects. Copies, history, drafts and your collaboration key are kept. Enabling it again never restarts a session. An agent is not required.",
        }}
        status={
          busy
            ? { kind: "writing" }
            : writeFailure !== null
              ? { kind: "failed", message: writeFailure }
              : saved
                ? { kind: "saved" }
                : { kind: "idle" }
        }
        onRetry={() => {
          if (retryChoice !== null) void choose(retryChoice);
        }}
      >
        <Switch
          label="Enable collaboration"
          checked={enabled}
          disabled={state === null || busy || state.phase === "ShuttingDown"}
          onChange={(value) => {
            void choose(value);
          }}
        />
      </SettingsRow>
      <CollaborationNameRow />
      <div aria-live="polite">
        {stateFailure !== null && writeFailure !== stateFailure && (
          <InlineNotice>{stateFailure}</InlineNotice>
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      </div>
    </SettingsSection>
  );
}
