import type {
  AgentSwitches,
  AgentTalkPolicy,
  AgentTalkSettings,
  ClaudeCodeCommands,
  ClaudeCodeSettings,
  ModelDefault,
  ModelPickerState,
  ModelRef,
  ModelVisibility,
  CodexSettings,
  ContainmentStatusView,
  InlineChatDefaults,
  ProviderKind,
  ProviderStatus,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `configure_agent`: validates the default model and reasoning effort against the models its
 * provider advertises (a real discovery with the saved executable and switches, never a turn) and
 * saves them; every other setting is kept. `agent_configuration` and `discover_agent` are in
 * `composer.ts`, shared with the composers.
 */
export function configureAgent(defaults: InlineChatDefaults): Promise<null> {
  return call("configure_agent", { defaults });
}

/**
 * `check_provider` (Check again): reads one provider's program, version, sign-in and models again
 * and returns its status; the other providers' facts are kept. Starts nothing for a provider that
 * is off. Cancellable under `operationId`.
 */
export function checkProvider(provider: ProviderKind, operationId: string): Promise<ProviderStatus> {
  return call("check_provider", { provider, operation_id: operationId });
}

/**
 * `refresh_sign_in`: what a window's return to the foreground reads again (SPEC-021 REQ-135.3): one
 * provider's program, version and sign-in, keeping the models it already listed. Cancellable under
 * `operationId`.
 */
export function refreshSignIn(provider: ProviderKind, operationId: string): Promise<ProviderStatus> {
  return call("refresh_sign_in", { provider, operation_id: operationId });
}

/**
 * `sign_in_provider` (Sign in, SPEC-021 REQ-135.2): the host opens the provider's own sign-in page
 * in the browser and this resolves when the provider reports the sign-in finished, with its status
 * read again. Only for a provider whose `sign_in_support.in_app` is true. Rejects with `Cancelled`
 * after a cancel of `operationId`; rejects when the provider's login timeout passes.
 */
export function signInProvider(provider: ProviderKind, operationId: string): Promise<ProviderStatus> {
  return call("sign_in_provider", { provider, operation_id: operationId });
}

/**
 * `sign_out_provider` (Sign out): the provider's own program removes its stored sign-in; resolves
 * with its status read again. Cancellable under `operationId`.
 */
export function signOutProvider(provider: ProviderKind, operationId: string): Promise<ProviderStatus> {
  return call("sign_out_provider", { provider, operation_id: operationId });
}

/** `agent_switches`: the saved shared switches (`[provider]`), which exist without a default model. */
export function agentSwitches(): Promise<AgentSwitches> {
  return call("agent_switches");
}

/**
 * `save_agent_switches`: saves the shared switches. It needs no default model and starts no
 * discovery; every other setting is kept.
 */
export function saveAgentSwitches(switches: AgentSwitches): Promise<null> {
  return call("save_agent_switches", { switches });
}

/** `model_picker_state`: filtered choices and table toggle eligibility, owned by the core. */
export function modelPickerState(): Promise<ModelPickerState> {
  return call("model_picker_state");
}

/** `model_visibility`: the saved picker choices (`model-visibility.json`) that the table's rows derive from. */
export function modelVisibility(): Promise<ModelVisibility> {
  return call("model_visibility");
}

/**
 * `save_model_visibility`: saves the whole set of shown models and levels in one write. The core
 * refuses a set with nothing shown and repairs defaults that become hidden.
 */
export function saveModelVisibility(visibility: ModelVisibility): Promise<null> {
  return call("save_model_visibility", { visibility });
}

/** `toggle_model_visibility`: edits one model or its reasoning level and repairs hidden defaults. */
export function toggleModelVisibility(model: ModelRef, effort: string | null, shown: boolean): Promise<null> {
  return call("toggle_model_visibility", { model, effort, shown });
}

/**
 * `containment_status`: the protection new agent contexts of `provider` get, with what the provider
 * reports about its sandbox and integrations; only for a provider whose protection is checked on
 * request (`OnRequest`). It starts only the provider's metadata read (never a turn or the
 * enforcement probe), so the caller asks for it on a person's action. Cancellable under `operationId`.
 */
export function containmentStatus(provider: ProviderKind, operationId: string): Promise<ContainmentStatusView> {
  return call("containment_status", { provider, operation_id: operationId });
}

/** `claude_code_settings`: Claude Code's saved section (turned on, optional path). Reads a file only. */
export function claudeCodeSettings(): Promise<ClaudeCodeSettings> {
  return call("claude_code_settings");
}

/** `save_claude_code_settings`: saves Claude Code's section; every other setting is kept. */
export function saveClaudeCodeSettings(settings: ClaudeCodeSettings): Promise<null> {
  return call("save_claude_code_settings", { settings });
}

/**
 * `claude_code_commands`: the "Allow Claude Code to run commands" setting (on unless turned off)
 * and whether this computer has the command sandbox. Reads a file only.
 */
export function claudeCodeCommands(): Promise<ClaudeCodeCommands> {
  return call("claude_code_commands");
}

/** `save_claude_code_commands`: saves the setting; it applies from the next Claude Code turn. */
export function saveClaudeCodeCommands(enabled: boolean): Promise<null> {
  return call("save_claude_code_commands", { enabled });
}

/**
 * `codex_settings`: Codex's saved settings (turned on, optional path, integration switches). Reads a
 * file only.
 */
export function codexSettings(): Promise<CodexSettings> {
  return call("codex_settings");
}

/** `save_codex_settings`: saves Codex's section; every other setting is kept. */
export function saveCodexSettings(settings: CodexSettings): Promise<null> {
  return call("save_codex_settings", { settings });
}

/**
 * `choose_program_file`: the native file dialog for a provider's executable (named by `title`);
 * the chosen absolute path, or `null` when cancelled.
 */
export function chooseProgramFile(title?: string): Promise<string | null> {
  return call("choose_program_file", { title: title ?? null });
}

/** The tail of the queued {@link updateCodexSettings} and {@link updateAgentSwitches} calls. */
let configurationUpdates: Promise<unknown> = Promise.resolve();

/** Runs `task` after every update queued before it; its own failure goes to its caller only. */
function serialized<T>(task: () => Promise<T>): Promise<T> {
  const update = configurationUpdates.then(task);
  // The queue only orders the updates; each caller still receives its own failure.
  configurationUpdates = update.catch(() => undefined);
  return update;
}

/**
 * Changes part of Codex's saved section: reads it, applies `change` and saves the result with
 * {@link saveCodexSettings}, because the core replaces the whole section. Updates run one at a
 * time, so two Codex settings changed in quick succession (the program and a switch) cannot both
 * read the same section and the later save undo the earlier one. Resolves with the saved section.
 */
export function updateCodexSettings(change: (saved: CodexSettings) => CodexSettings): Promise<CodexSettings> {
  return serialized(async () => {
    const next = change(await codexSettings());
    await saveCodexSettings(next);
    return next;
  });
}

/**
 * Changes the saved shared switches: reads them, applies `change` and saves them with
 * {@link saveAgentSwitches}, in the same queue as {@link updateCodexSettings}. Resolves with the
 * saved switches.
 */
export function updateAgentSwitches(change: (saved: AgentSwitches) => AgentSwitches): Promise<AgentSwitches> {
  return serialized(async () => {
    const next = change(await agentSwitches());
    await saveAgentSwitches(next);
    return next;
  });
}

/** `inline_chat_defaults`: the effective app Discussions default; `null` requires setup. */
export function inlineChatDefaults(): Promise<InlineChatDefaults | null> {
  return call("inline_chat_defaults");
}

/** `save_inline_chat_defaults`: saves the default model and effort of new discussions. */
export function saveInlineChatDefaults(defaults: InlineChatDefaults): Promise<null> {
  return call("save_inline_chat_defaults", { defaults });
}

/** `diagram_repair_defaults`: the inherit/explicit preference of diagram repair. */
export function diagramRepairDefaults(): Promise<ModelDefault> {
  return call("diagram_repair_defaults");
}

/** `save_diagram_repair_defaults`: saves the model and effort of diagram repair. */
export function saveDiagramRepairDefaults(defaults: ModelDefault): Promise<null> {
  return call("save_diagram_repair_defaults", { defaults });
}

/** Resolves the repair model in the core; `null` requires setup and starts no provider. */
export function effectiveDiagramRepairDefaults(): Promise<InlineChatDefaults | null> {
  return call("effective_diagram_repair_defaults");
}

/** `agent_talk_settings`: "Let others talk to my agent" and the per-person overrides (SPEC-018 REQ-115.4). */
export function agentTalkSettings(): Promise<AgentTalkSettings> {
  return call("agent_talk_settings");
}

/** `set_agent_talk_policy`: saves the global choice; returns the settings as saved. */
export function setAgentTalkPolicy(policy: AgentTalkPolicy): Promise<AgentTalkSettings> {
  return call("set_agent_talk_policy", { policy });
}

/**
 * `set_agent_talk_override`: saves one person's choice by device key pin, or clears it with `null`
 * so the person follows the global choice again; returns the settings as saved.
 */
export function setAgentTalkOverride(
  pin: string,
  policy: AgentTalkPolicy | null,
): Promise<AgentTalkSettings> {
  return call("set_agent_talk_override", { pin, policy });
}
