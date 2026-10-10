import type { InstallState, ProviderKind, ProviderStatus } from "../../generated/bindings";

/** What a provider section shows: a short state and, when it cannot run turns, what resolves it. */
export interface InstallStateView {
  label: string;
  /** Whether the state blocks turns (shown in the warning color). */
  unavailable: boolean;
  /** Guidance for a state that blocks turns; `null` when ready or off. */
  guidance: string | null;
}

/** The providers Settings lists, in selector order, with the names people read. */
export const providerNames: Readonly<Record<ProviderKind, string>> = {
  Codex: "Codex",
  ClaudeCode: "Claude Code",
};

/** The command that starts a provider's own program, for guidance texts. */
const programNames: Readonly<Record<ProviderKind, string>> = { Codex: "codex", ClaudeCode: "claude" };

/** Sentence-case text for the core's typed installation state (SPEC-010 REQ-063.2). */
export function installStateView(provider: ProviderKind, state: InstallState): InstallStateView {
  const name = providerNames[provider];
  if (state === "Disabled") return { label: "Off", unavailable: false, guidance: null };
  if (state === "Ready") return { label: "Ready", unavailable: false, guidance: null };
  if (state === "NotInstalled") {
    return {
      label: "Not installed",
      unavailable: true,
      guidance: `Install ${name}, or choose the path of its native ${programNames[provider]} program. Launcher scripts are never run.`,
    };
  }
  if (state === "NotSignedIn") {
    return {
      label: "Not signed in",
      unavailable: true,
      guidance: `Sign in through ${name} itself (run ${programNames[provider]} and use /login), then check again. Peer Spec never asks for your credentials.`,
    };
  }
  if ("TooOld" in state) {
    return {
      label: "Too old",
      unavailable: true,
      guidance: `Update ${name} to ${state.TooOld.minimum} or newer, then check again.`,
    };
  }
  return { label: "Unavailable", unavailable: true, guidance: state.Unavailable.reason };
}

/**
 * The state line of a provider section: "Checking…" while a discovery runs, "Not checked" before
 * any did, else the state with its version when the provider can run turns.
 */
export function stateLine(
  status: ProviderStatus | undefined,
  checking: boolean,
): { text: string; unavailable: boolean } {
  if (checking) return { text: "Checking…", unavailable: false };
  if (status === undefined) return { text: "Not checked", unavailable: false };
  const view = installStateView(status.provider, status.state);
  const version = status.version !== null && !view.unavailable ? ` (${status.version})` : "";
  return { text: `${view.label}${version}`, unavailable: view.unavailable };
}
