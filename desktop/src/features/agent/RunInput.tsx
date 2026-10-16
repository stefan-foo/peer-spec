import type { ReactElement } from "react";

import { formatBytes, Icon, InlineNotice } from "../../components";
import type { AgentRun, AgentRunInput } from "../../generated/bindings";
import { CopyButton } from "./CopyButton";
import { copyText, inputTokenLabel, tokenLabel } from "./turnInput";
import { TurnInputPart } from "./TurnInputPart";
import { useRunInput } from "./useRunData";
import { useRunInputEntries } from "./useRunInputEntries";

import "./workLine.css";

/**
 * The "Instructions sent" disclosure of a run's details (SPEC-020 REQ-132.3): exactly what its agent
 * received for the turn, read-only. It is folded; opened, it lists the instructions, the prompt and
 * each context entry by name and size, each opened on its own. Untrusted entries (the discussion and
 * its references) are read only when opened. A run without a record shows nothing.
 *
 * It is not in the "Run details" popover: that one is plain text that closes when the pointer leaves
 * and is hidden from assistive technology, so it cannot hold Copy, folds and lazy reads, and a worker
 * run has no such control. It is one quiet line until opened.
 */
export function RunInput({ run }: { run: AgentRun }): ReactElement | null {
  const { input, failure } = useRunInput(run.run_id, run.status);
  if (failure !== null) {
    return (
      <InlineNotice density="compact" title="Couldn’t read the instructions sent">
        {failure}
      </InlineNotice>
    );
  }
  return input === null ? null : <RunInputDisclosure key={run.run_id} runId={run.run_id} input={input} />;
}

function RunInputDisclosure({ runId, input }: { runId: string; input: AgentRunInput }): ReactElement {
  const entries = useRunInputEntries(runId);
  // Copying is the person asking for everything, so it reads the entries that were not opened.
  const read = async (): Promise<string> =>
    copyText([
      { name: "Instructions", text: input.instructions },
      { name: "Prompt", text: input.prompt },
      ...(await Promise.all(
        input.entries.map(async (entry) => ({
          name: entry.name,
          text: entry.text ?? (await entries.load(entry.name)),
        })),
      )),
    ]);
  return (
    <div className="agent-work-line agent-run-input">
      <details>
        <summary>
          <span className="agent-work-chevron" aria-hidden="true">
            <Icon name="disclosure" size={11} />
          </span>
          Instructions sent
          <small className="agent-input-meta">{inputTokenLabel(input)}</small>
        </summary>
        <div className="agent-input-parts">
          <TurnInputPart
            label="Instructions"
            meta={tokenLabel(input.instructions.length)}
            text={input.instructions}
          />
          <TurnInputPart label="Prompt" meta={tokenLabel(input.prompt.length)} text={input.prompt} />
          {input.entries.map((entry) => (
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
          <CopyButton read={read} />
        </div>
      </details>
    </div>
  );
}
