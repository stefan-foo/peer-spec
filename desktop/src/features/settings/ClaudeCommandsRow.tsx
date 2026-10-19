import { type ReactElement, useEffect, useState } from "react";

import { Switch } from "../../components";
import type { ClaudeCodeCommands } from "../../generated/bindings";
import { claudeCodeCommands, saveClaudeCodeCommands } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { claudeCommandsInfo, claudeCommandsLabel, claudeCommandsTag } from "./claudeCommands";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/**
 * "Allow Claude Code to run commands": on by default only where the OS has the command sandbox (SPEC-026 D9), saved at once and
 * applied from the next Claude Code turn. The core says whether the OS has the command sandbox;
 * without one the info popover and the "Not sandboxed" tag say commands are unconfined.
 */
export function ClaudeCommandsRow(): ReactElement {
  const [commands, setCommands] = useState<ClaudeCodeCommands | null>(null);
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const choice = useSavedChoice<boolean>(async (enabled) => {
    await saveClaudeCodeCommands(enabled);
    setCommands((current) => (current === null ? current : { ...current, enabled }));
  });
  const { load } = choice;
  useEffect(() => {
    let current = true;
    claudeCodeCommands().then(
      (read) => {
        if (!current) return;
        setCommands(read);
        load(read.enabled);
      },
      (error: unknown) => {
        if (current) setReadFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [load]);

  const sandboxed = commands?.sandboxed ?? true;
  return (
    <SettingsRow
      label={claudeCommandsLabel}
      tag={commands === null ? undefined : claudeCommandsTag(commands, choice.value === true)}
      info={claudeCommandsInfo(sandboxed)}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      <Switch
        label={claudeCommandsLabel}
        checked={choice.value === true}
        disabled={choice.busy}
        onChange={choice.choose}
      />
    </SettingsRow>
  );
}
