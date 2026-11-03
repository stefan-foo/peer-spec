import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice } from "../../components";
import { describeFailure, hasHost } from "../../ipc/host";
import { agentInstructions, saveAgentInstructions } from "../../ipc/prompts";
import { type RowStatus, savedStatusMilliseconds } from "./savedChoice";
import { RowStatusView } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/** How long typing pauses before the instructions are saved. */
export const instructionsPauseMilliseconds = 1000;

/**
 * Instructions (SPEC-035 D11): text sent ahead of every message to the agent. Typing is saved after
 * a short pause and when the field loses focus, and what is still unsaved is saved when Settings
 * closes, so there is no draft to keep or discard. A save that fails keeps the text and offers
 * Retry. A change made in another window is shown unless this field holds unsaved text.
 */
export function AgentInstructionsSettings(): ReactElement {
  const [text, setText] = useState<string | null>(null);
  const [status, setStatus] = useState<RowStatus>({ kind: "idle" });
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [retries, setRetries] = useState(0);
  // Another window saved the instructions.
  const settingsRevision = useSettingsRevision("Instructions");
  const saved = useRef<string | null>(null);
  const latest = useRef<string | null>(null);
  const writing = useRef(false);
  const pause = useRef<number | undefined>(undefined);
  const savedStatus = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    agentInstructions()
      .then((stored) => {
        if (!current) return;
        setLoadFailure(null);
        // Unsaved text is the newer word; only the stored value moves.
        const unsaved = latest.current !== null && latest.current !== saved.current;
        saved.current = stored;
        if (!unsaved) {
          latest.current = stored;
          setText(stored);
        }
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, retries]);

  /** Saves the text until nothing is left unsaved; one write runs at a time. */
  const flush = useCallback(async (): Promise<void> => {
    window.clearTimeout(pause.current);
    if (writing.current) return;
    writing.current = true;
    try {
      while (latest.current !== null && latest.current !== saved.current) {
        const next = latest.current;
        window.clearTimeout(savedStatus.current);
        setStatus({ kind: "writing" });
        try {
          await saveAgentInstructions(next);
        } catch (error: unknown) {
          setStatus({ kind: "failed", message: describeFailure(error) });
          return;
        }
        saved.current = next;
        setStatus({ kind: "saved" });
        savedStatus.current = window.setTimeout(() => {
          setStatus((now) => (now.kind === "saved" ? { kind: "idle" } : now));
        }, savedStatusMilliseconds);
      }
    } finally {
      writing.current = false;
    }
  }, []);

  // Closing Settings saves what the pause had not.
  useEffect(
    () => () => {
      window.clearTimeout(savedStatus.current);
      void flush();
    },
    [flush],
  );

  const edit = (next: string): void => {
    latest.current = next;
    setText(next);
    window.clearTimeout(pause.current);
    pause.current = window.setTimeout(() => {
      void flush();
    }, instructionsPauseMilliseconds);
  };

  return (
    <SettingsSection title="Instructions" actions={<RowStatusView status={status} />}>
      {loadFailure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{loadFailure}</InlineNotice>
          <Button
            onClick={() => {
              setRetries((count) => count + 1);
            }}
          >
            Retry
          </Button>
        </div>
      )}
      {text !== null && (
        <textarea
          className="settings-instructions"
          aria-label="Instructions"
          spellCheck
          rows={6}
          value={text}
          onChange={(event) => {
            edit(event.target.value);
          }}
          onBlur={() => {
            void flush();
          }}
        />
      )}
      {status.kind === "failed" && (
        <div className="settings-row-notice">
          <InlineNotice>{status.message}</InlineNotice>
          <Button
            onClick={() => {
              void flush();
            }}
          >
            Retry
          </Button>
        </div>
      )}
    </SettingsSection>
  );
}
