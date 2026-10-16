import { type ReactElement, type ReactNode, useState } from "react";

import { formatBytes, Icon, IconButton, InlineNotice } from "../../components";
import type { AgentRun, AgentRunInput } from "../../generated/bindings";
import { CopyButton } from "./CopyButton";
import { copyText, tokenLabel } from "./turnInput";
import { TurnInputPart } from "./TurnInputPart";
import { useRunInput } from "./useRunData";
import { useRunInputEntries } from "./useRunInputEntries";

import "./workLine.css";

/**
 * "Instructions sent" of a run (SPEC-020 REQ-132.3, D12): exactly what its agent received for the
 * turn, read-only. Only what matters now is in the foreground, so it is not a line of its own: the
 * run's line (`children`) gets a small button, `null` for a run without a record, that opens the
 * instructions below that line. Opened, it lists the instructions, the prompt and each context
 * entry by name and size, each opened on its own; untrusted entries (the discussion and its
 * references) are read only when opened.
 *
 * It is not in the "Run details" popover: that one is plain text that closes when the pointer leaves
 * and is hidden from assistive technology, so it cannot hold Copy, folds and lazy reads.
 */
export function RunInput({
  run,
  children: line,
}: {
  run: AgentRun;
  /** The run's line, given the button that opens the instructions (`null` when there are none). */
  children: (button: ReactNode) => ReactNode;
}): ReactElement {
  const { input, failure } = useRunInput(run.run_id, run.status);
  // The run whose instructions are open, so another run of the composer starts closed.
  const [openRun, setOpenRun] = useState<string | null>(null);
  const open = input !== null && openRun === run.run_id;
  const button =
    input === null ? null : (
      <IconButton
        size="mini"
        variant="borderless"
        label="Instructions sent"
        aria-expanded={open}
        icon={<Icon name="document" size={12} />}
        onClick={() => {
          setOpenRun(open ? null : run.run_id);
        }}
      />
    );
  return (
    <>
      {line(button)}
      {failure !== null && (
        <InlineNotice density="compact" title="Couldn’t read the instructions sent">
          {failure}
        </InlineNotice>
      )}
      {open && <RunInputParts key={run.run_id} runId={run.run_id} input={input} />}
    </>
  );
}

function RunInputParts({ runId, input }: { runId: string; input: AgentRunInput }): ReactElement {
  const entries = useRunInputEntries(runId);
  // Copying is the person asking for everything, so it reads the entries that were not opened.
  const read = async (): Promise<string> =>
    copyText([
      { name: "Instructions", text: input.instructions.text },
      { name: "Prompt", text: input.prompt.text },
      ...(await Promise.all(
        input.entries.map(async (entry) => ({
          name: entry.name,
          text: entry.text ?? (await entries.load(entry.name)),
        })),
      )),
    ]);
  return (
    <div className="agent-run-input agent-input-parts" role="region" aria-label="Instructions sent">
      <TurnInputPart
        label="Instructions"
        meta={tokenLabel(input.instructions.bytes)}
        text={input.instructions.text}
      />
      <TurnInputPart label="Prompt" meta={tokenLabel(input.prompt.bytes)} text={input.prompt.text} />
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
  );
}
