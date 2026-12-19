import { capitalize } from "../../components/capitalize";
import type { ModelSource, ProviderKind, ProviderStatus, SignInState } from "../../generated/bindings";

/** What a provider row shows: a short state and, when it cannot run turns, what resolves it. */
export interface InstallStateView {
  label: string;
  /** Whether the state blocks turns (shown in the warning color). */
  unavailable: boolean;
  /** Guidance for a state that blocks turns; `null` when ready, off or resolved by the sign-in block. */
  guidance: string | null;
}

/**
 * The names people read, for the places that have no provider status at hand (a model's group, the
 * limits, the search terms); a status carries the core's own `display_name`.
 */
export const providerNames: Readonly<Record<ProviderKind, string>> = {
  codex: "ChatGPT",
  claude: "Claude Code",
  opencode: "OpenCode",
  antigravity: "Google Antigravity",
};

/** What each provider calls a subscription sign-in, so a row reads "ChatGPT plan" or "Claude subscription". */
const subscriptionNames: Readonly<Record<ProviderKind, string>> = {
  codex: "ChatGPT plan",
  claude: "Claude subscription",
  opencode: "Backend subscription",
  antigravity: "Google account",
};

/** Who publishes each provider's program, whose terms apply to the person's own sign-in (SPEC-021 D9). */
export const vendorNames: Readonly<Record<ProviderKind, string>> = {
  codex: "OpenAI",
  claude: "Anthropic",
  opencode: "OpenCode and your model provider",
  antigravity: "Google",
};

/** How PeerSpec looks for each provider's program, for the Program row's info popover. */
export const executableInfo: Readonly<Record<ProviderKind, string>> = {
  codex:
    "ChatGPT uses the Codex CLI. PeerSpec looks for the native codex executable at the path you chose, in the configured install directory, in the operating system's installer locations, on PATH, then in known package layouts. It starts the executable directly.",
  claude:
    "PeerSpec starts Claude Code without a shell and uses the path you chose, else the native installer's location, the PATH, then known package links. Launcher scripts are never run. PeerSpec never reads or stores your Claude account.",
  opencode:
    "PeerSpec starts your native OpenCode program without a shell, using the path you chose, else its installer location, the PATH or known package links. Sign in to model backends with opencode auth login. Claude models use the Anthropic key stored by OpenCode. PeerSpec never reads or stores that key.",
  antigravity:
    "Choose the Google Antigravity CLI executable (agy). The Antigravity desktop editor is a separate program.",
};

/** The command that starts a provider's own program, for guidance texts. */
const programNames: Readonly<Record<ProviderKind, string>> = {
  codex: "codex",
  claude: "claude",
  opencode: "opencode",
  antigravity: "agy",
};

/** Product name of the installed program when it differs from the provider's display name. */
export function providerProgramName(provider: ProviderKind): string {
  if (provider === "codex") return "Codex CLI";
  if (provider === "antigravity") return "Google Antigravity CLI";
  return providerNames[provider];
}

/** The terms posture shown in a provider's info popover (D9): its own sign-in, its vendor's terms. */
export function termsText(status: Pick<ProviderStatus, "provider" | "display_name">): string {
  return `Uses your own ${status.display_name} sign-in. ${vendorNames[status.provider]}'s terms apply.`;
}

/** Sentence-case text for the core's typed installation state (SPEC-010 REQ-063.2). */
export function installStateView(
  status: Pick<ProviderStatus, "provider" | "display_name" | "state">,
): InstallStateView {
  const { provider, state } = status;
  const program = providerProgramName(provider);
  if (state === "Disabled") return { label: "Off", unavailable: false, guidance: null };
  if (state === "Ready") return { label: "Ready", unavailable: false, guidance: null };
  if (state === "NotInstalled") {
    return {
      label: "Not installed",
      unavailable: true,
      guidance: `Install ${program}, or use Choose… to select the ${programNames[provider]} executable.`,
    };
  }
  // The sign-in block of the details says how to sign in; no second guidance repeats it.
  if (state === "NotSignedIn") return { label: "Not signed in", unavailable: true, guidance: null };
  if ("TooOld" in state) {
    return {
      label: "Too old",
      unavailable: true,
      guidance: `Update ${program} to ${state.TooOld.minimum} or newer, then check again.`,
    };
  }
  return { label: "Unavailable", unavailable: true, guidance: state.Unavailable.reason };
}

/**
 * Where a provider's model list comes from (REQ-140.2): "From the program", or the "Built-in list"
 * PeerSpec falls back to when the program's own list could not be read. The built-in list comes
 * with the `explanation` that says so and why; a list from the program needs none.
 */
export function modelSourceView(
  provider: ProviderKind,
  source: ModelSource,
): { label: string; explanation: string | null } {
  if (source === "Program") return { label: "From the program", explanation: null };
  return {
    label: "Built-in list",
    explanation: `This list is not from the ${providerProgramName(provider)} program: PeerSpec could not read the program's models, so it shows its own built-in list. Reason: ${source.Curated.reason}`,
  };
}

/** How a sign-in reads on a row: plain, a method that bills an API account, or not known. */
export interface SignInLabel {
  text: string;
  tone: "plain" | "billing" | "unknown";
}

/**
 * The sign-in as a row and the details word it (SPEC-021 D2, D3): the method the program reported,
 * "Sign-in unknown" when it was not read (never "signed in"), and an API key marked as billing so a
 * usage-billed account is never a surprise (REQ-135.4). An unrecognised method shows the program's
 * own label verbatim.
 */
export function signInLabel(provider: ProviderKind, signIn: SignInState): SignInLabel {
  if (signIn === "NotSignedIn") return { text: "Not signed in", tone: "plain" };
  if (signIn === "NotRequired") return { text: "No sign-in needed", tone: "plain" };
  if ("Unknown" in signIn) {
    return provider === "opencode"
      ? { text: "Managed by OpenCode", tone: "plain" }
      : { text: "Sign-in unknown", tone: "unknown" };
  }
  const { method } = signIn.SignedIn;
  if (method === "ApiKey") return { text: "API key", tone: "billing" };
  if ("CloudProvider" in method) return { text: method.CloudProvider.name, tone: "plain" };
  if ("Other" in method) return { text: method.Other.label, tone: "plain" };
  const plan = method.Subscription.plan;
  const base = subscriptionNames[provider];
  return { text: plan === null ? base : `${base} (${capitalize(plan)})`, tone: "plain" };
}

/** What a provider's row says: the state, the version and the sign-in, each only when it is known. */
export interface ProviderRowSummary {
  state: string;
  /** The state blocks turns, shown in the warning color. */
  unavailable: boolean;
  version: string | null;
  signIn: SignInLabel | null;
}

/**
 * The summary of one provider's row. A provider that is off is only "Off"; a check still running
 * says "Checking…". The sign-in shows beside a ready provider only: a state that already says
 * "Not signed in" or "Not installed" needs no second word.
 */
export function providerRowSummary(status: ProviderStatus, checking: boolean): ProviderRowSummary {
  if (checking) return { state: "Checking…", unavailable: false, version: null, signIn: null };
  if (!status.enabled) return { state: "Off", unavailable: false, version: null, signIn: null };
  const view = installStateView(status);
  return {
    state: view.label,
    unavailable: view.unavailable,
    version: status.state === "NotInstalled" ? null : status.version,
    signIn: status.state === "Ready" ? signInLabel(status.provider, status.sign_in) : null,
  };
}

/**
 * Why a provider offers no models, as one short phrase for the Models page: "Off", "Not installed",
 * "Not signed in", "Too old" or "Unavailable: <the core's reason>". `null` when the provider is on
 * and ready, so nothing is missing.
 */
export function providerNotReadyReason(status: ProviderStatus): string | null {
  if (!status.enabled) return "Off";
  if (status.state === "Ready") return null;
  const { label } = installStateView(status);
  return typeof status.state === "object" && "Unavailable" in status.state
    ? `${label}: ${status.state.Unavailable.reason}`
    : label;
}
