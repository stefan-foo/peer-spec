import type { ClaudeCodeCommands } from "../../generated/bindings";

/** The setting's label in Settings › Providers › Claude Code (SPEC-016 DD-08, SPEC-021 D2). */
export const claudeCommandsLabel = "Allow Claude Code to run commands";

/**
 * The explanation behind the setting's info icon. The core reports whether this computer has the
 * command sandbox (`sandboxed`); without it the popover says what that means instead of naming a
 * confinement that does not exist.
 */
export function claudeCommandsInfo(sandboxed: boolean): { title: string; details: string } {
  const applies = "With this off, Claude Code can only edit files. The switch applies from the next turn.";
  return {
    title: "About running commands",
    details: sandboxed
      ? `Claude Code runs commands in its sandbox, in the agent’s copy of the specification: they can write only there and to temporary folders. ${applies}`
      : `Commands are not sandboxed on this computer and can change files outside the specification copy, including your own files. ${applies}`,
  };
}

/** The tag after the label: commands that are on without a sandbox say so. */
export function claudeCommandsTag(commands: ClaudeCodeCommands, enabled: boolean): string | undefined {
  return enabled && !commands.sandboxed ? "Not sandboxed" : undefined;
}
