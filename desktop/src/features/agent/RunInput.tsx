import type { ReactElement } from "react";

import { Button, formatBytes, InlineNotice, ModalDialog } from "../../components";
import type { AgentRunInput } from "../../generated/bindings";
import { CopyButton } from "./CopyButton";
import { copyText, tokenLabel } from "./turnInput";
import { TurnInputPart } from "./TurnInputPart";
import { useRunInput } from "./useRunData";
import { useRunInputEntries } from "./useRunInputEntries";

import "./turnInput.css";

/** Read-only input of one transcript turn. Untrusted context is read only when opened or copied. */
export function RunInput({ runId, onClose }: { runId: string; onClose: () => void }): ReactElement {
  const { input, failure, loaded } = useRunInput(runId);
  return (
    <ModalDialog
      title="Instructions sent"
      onCancel={onClose}
      className="agent-input-dialog"
      dismissOnOutsidePress
    >
      <div className="dialog-form">
        {!loaded && <p role="status">Reading instructions…</p>}
        {failure !== null && (
          <InlineNotice title="Couldn’t read the instructions sent">{failure}</InlineNotice>
        )}
        {loaded && failure === null && input === null && <p>No instructions were recorded for this turn.</p>}
        {input !== null && (
          <>
            <details className="agent-input-delivery">
              <summary>What is sent and when</summary>
              <dl>
                <dt>Session setup</dt>
                <dd>
                  Peer Spec supplies the stable agent instructions when the agent’s session starts. When a
                  Peer Spec update changes them, the next turn sends the new text once.
                </dd>
                <dt>Every turn</dt>
                <dd>
                  The prompt, current action facts and the turn’s own folders are sent each time. The agent
                  retains the earlier conversation in its session.
                </dd>
                <dt>First turn, then when changed</dt>
                <dd>
                  The copy, specification and repository paths, web access, the selected passage and
                  repository instructions are sent on the session’s first turn, when they change and after the
                  agent compacts its session. Otherwise, a reference to the repository instructions already
                  sent replaces the full text.
                </dd>
                <dt>As needed</dt>
                <dd>
                  Unseen discussion messages, references and source excerpts are included when relevant.
                  Project context and review tools are included for turns that use them. The sections below
                  show the exact input recorded for this turn.
                </dd>
              </dl>
            </details>
            <RunInputParts key={runId} runId={runId} input={input} />
          </>
        )}
        <div className="dialog-actions">
          <Button onClick={onClose}>Close</Button>
        </div>
      </div>
    </ModalDialog>
  );
}

/** Providers can deliver the stable instructions in a context entry. The Instructions part shows them once. */
const instructionsEntryName = "peerspec_instructions";

function RunInputParts({ runId, input }: { runId: string; input: AgentRunInput }): ReactElement {
  const entries = useRunInputEntries(runId);
  const updated = input.instructions_delivery === "Updated";
  const instructionsLabel = updated ? "Instructions (updated this turn)" : "Instructions";
  const shownEntries = input.instructions
    ? input.entries.filter((entry) => entry.name !== instructionsEntryName)
    : input.entries;
  // Copying is the person asking for everything, so it reads the entries that were not opened.
  const read = async (): Promise<string> =>
    copyText([
      ...(input.instructions ? [{ name: instructionsLabel, text: input.instructions.text }] : []),
      { name: "Prompt", text: input.prompt.text },
      ...(await Promise.all(
        shownEntries.map(async (entry) => ({
          name: entry.name,
          text: entry.text ?? (await entries.load(entry.name)),
        })),
      )),
      ...(input.output_schema ? [{ name: "Output format", text: input.output_schema.text }] : []),
    ]);
  return (
    <div className="agent-run-input agent-input-parts" role="region" aria-label="Instructions sent">
      {input.instructions ? (
        <TurnInputPart
          label={instructionsLabel}
          meta={tokenLabel(input.instructions.bytes)}
          text={input.instructions.text}
        />
      ) : (
        <p className="agent-input-unchanged">
          Instructions
          <small className="agent-input-meta">Unchanged since an earlier turn</small>
        </p>
      )}
      <TurnInputPart label="Prompt" meta={tokenLabel(input.prompt.bytes)} text={input.prompt.text} />
      {shownEntries.map((entry) => (
        <TurnInputPart
          key={entry.name}
          label={entry.name}
          meta={formatBytes(entry.bytes)}
          text={entry.text ?? entries.texts.get(entry.name) ?? null}
          failure={entries.failures.get(entry.name) ?? null}
          onOpen={() => {
            // A failed read is shown on the entry, which tries again when it is opened again.
            if (entry.text === null) entries.load(entry.name).catch(() => undefined);
          }}
        />
      ))}
      {input.output_schema && (
        <TurnInputPart
          label="Output format"
          meta={tokenLabel(input.output_schema.bytes)}
          text={input.output_schema.text}
        />
      )}
      <CopyButton read={read} />
    </div>
  );
}
