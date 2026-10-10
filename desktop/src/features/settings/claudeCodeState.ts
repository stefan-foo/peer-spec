import type { ClaudeCodeState } from "../../generated/bindings";

/** What the Claude Code row shows: a short state and, when it cannot run turns, what resolves it. */
export interface ClaudeCodeStateView {
  label: string;
  /** Whether the state blocks turns (shown in the warning color). */
  unavailable: boolean;
  /** Guidance for a state that blocks turns; `null` when ready or off. */
  guidance: string | null;
}

/** Sentence-case text for the core's typed Claude Code state (SPEC-010 REQ-063.2). */
export function claudeCodeStateView(state: ClaudeCodeState): ClaudeCodeStateView {
  if (state === "Disabled") return { label: "Off", unavailable: false, guidance: null };
  if (state === "Ready") return { label: "Ready", unavailable: false, guidance: null };
  if (state === "NotInstalled") {
    return {
      label: "Not installed",
      unavailable: true,
      guidance:
        "Install Claude Code, or enter the path of its native claude program. Launcher scripts are never run.",
    };
  }
  if (state === "NotSignedIn") {
    return {
      label: "Not signed in",
      unavailable: true,
      guidance: "Sign in through Claude Code itself (run claude and use /login), then check again.",
    };
  }
  if ("TooOld" in state) {
    return {
      label: "Too old",
      unavailable: true,
      guidance: `Update Claude Code to ${state.TooOld.minimum} or newer, then check again.`,
    };
  }
  return { label: "Unavailable", unavailable: true, guidance: state.Unavailable.reason };
}
