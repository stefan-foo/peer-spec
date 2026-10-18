import type {
  InstallState,
  ModelSource,
  ProviderKind,
  ProviderStatus,
  SignInState,
} from "../../generated/bindings";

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
  codex: "Codex",
  claude: "Claude Code",
};

/** What each provider calls a subscription sign-in, so a row reads "ChatGPT plan" or "Claude subscription". */
const subscriptionNames: Readonly<Record<ProviderKind, string>> = {
  codex: "ChatGPT plan",
  claude: "Claude subscription",
};

/** Who publishes each provider's program, whose terms apply to the person's own sign-in (SPEC-021 D9). */
const vendorNames: Readonly<Record<ProviderKind, string>> = { codex: "OpenAI", claude: "Anthropic" };

/** How Peer Spec looks for each provider's program, for the Program row's info popover. */
export const executableInfo: Readonly<Record<ProviderKind, string>> = {
  codex:
    "Peer Spec starts Codex without a shell and uses the first of these that starts as a native program: the path you chose, the Codex install directory variable, the operating system's official installer locations, the PATH, then known package layouts. Launcher scripts are never run.",
  claude:
    "Peer Spec starts Claude Code without a shell and uses the path you chose, else the native installer's location, the PATH, then known package links. Launcher scripts are never run. Peer Spec never reads or stores your Claude account.",
};

/** The command that starts a provider's own program, for guidance texts. */
const programNames: Readonly<Record<ProviderKind, string>> = { codex: "codex", claude: "claude" };

/** The terms posture shown in a provider's info popover (D9): its own sign-in, its vendor's terms. */
export function termsText(status: Pick<ProviderStatus, "provider" | "display_name">): string {
  return `Uses your own ${status.display_name} sign-in. ${vendorNames[status.provider]}'s terms apply.`;
}

/** Sentence-case text for the core's typed installation state (SPEC-010 REQ-063.2). */
export function installStateView(
  status: Pick<ProviderStatus, "provider" | "display_name" | "state">,
): InstallStateView {
  const { provider, display_name: name, state } = status;
  if (state === "Disabled") return { label: "Off", unavailable: false, guidance: null };
  if (state === "Ready") return { label: "Ready", unavailable: false, guidance: null };
  if (state === "NotInstalled") {
    return {
      label: "Not installed",
      unavailable: true,
      guidance: `Install ${name}, or choose the path of its native ${programNames[provider]} program. Launcher scripts are never run.`,
    };
  }
  // The sign-in block of the details says how to sign in; no second guidance repeats it.
  if (state === "NotSignedIn") return { label: "Not signed in", unavailable: true, guidance: null };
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
 * Where a provider's model list comes from (REQ-140.2): "From the program", or the "Built-in list"
 * Peer Spec falls back to when the program's own list could not be read. The built-in list comes
 * with the `explanation` that says so and why; a list from the program needs none.
 */
export function modelSourceView(
  name: string,
  source: ModelSource,
): { label: string; explanation: string | null } {
  if (source === "Program") return { label: "From the program", explanation: null };
  return {
    label: "Built-in list",
    explanation: `This list is not from the ${name} program: Peer Spec could not read the program's models, so it shows its own built-in list. Reason: ${source.Curated.reason}`,
  };
}

/** How a sign-in reads on a row: plain, a method that bills an API account, or not known. */
export interface SignInLabel {
  text: string;
  tone: "plain" | "billing" | "unknown";
}

/** `plus` becomes "Plus", the way the plan is worded beside the subscription's name. */
function planLabel(plan: string): string {
  return `${plan.charAt(0).toUpperCase()}${plan.slice(1)}`;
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
  if ("Unknown" in signIn) return { text: "Sign-in unknown", tone: "unknown" };
  const { method } = signIn.SignedIn;
  if (method === "ApiKey") return { text: "API key", tone: "billing" };
  if ("CloudProvider" in method) return { text: method.CloudProvider.name, tone: "plain" };
  if ("Other" in method) return { text: method.Other.label, tone: "plain" };
  const plan = method.Subscription.plan;
  const base = subscriptionNames[provider];
  return { text: plan === null ? base : `${base} (${planLabel(plan)})`, tone: "plain" };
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
  const view = installStateView(status);
  if (status.state === "Ready") return null;
  return typeof status.state === "object" && "Unavailable" in status.state && view.guidance !== null
    ? `${view.label}: ${view.guidance}`
    : view.label;
}
