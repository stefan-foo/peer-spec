import type {
  AgentTalkPolicy,
  ApprovalMode,
  AgentTalkSettings,
  ClaudeCodeCommands,
  ModelDefault,
  ModelPickerState,
  ModelRef,
  ContainmentStatusView,
  DefaultModels,
  InlineChatDefaults,
  ProviderApprovals,
  ProviderKind,
  ProviderProgram,
  ProviderStatus,
  SessionSwitch,
  SessionSwitches,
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
 * `sign_in_with_api_key` (Use API key): passes the pasted key once to the provider's own key login,
 * which stores it, and resolves with the provider's status read again. Peer Spec keeps nothing of
 * the key and no failure quotes it. Only for a provider whose `sign_in_support.api_key` is `InApp`.
 * Rejects with `Cancelled` after a cancel of `operationId`.
 */
export function signInWithApiKey(
  provider: ProviderKind,
  apiKey: string,
  operationId: string,
): Promise<ProviderStatus> {
  return call("sign_in_with_api_key", { provider, api_key: apiKey, operation_id: operationId });
}

/**
 * `sign_out_provider` (Sign out): the provider's own program removes its stored sign-in; resolves
 * with its status read again. Cancellable under `operationId`.
 */
export function signOutProvider(provider: ProviderKind, operationId: string): Promise<ProviderStatus> {
  return call("sign_out_provider", { provider, operation_id: operationId });
}

/**
 * `session_switches`: the switches newly started provider processes apply (Codex's integrations
 * and the shared diagnostics switch), which exist without a default model. Reads a file only.
 */
export function sessionSwitches(): Promise<SessionSwitches> {
  return call("session_switches");
}

/**
 * `save_session_switch`: saves one switch, keeping every other setting, and resolves with the
 * switches as saved. It needs no default model and starts no discovery.
 */
export function saveSessionSwitch(name: SessionSwitch, enabled: boolean): Promise<SessionSwitches> {
  return call("save_session_switch", { switch: name, enabled });
}

/** `model_picker_state`: filtered choices and table toggle eligibility, owned by the core. */
export function modelPickerState(): Promise<ModelPickerState> {
  return call("model_picker_state");
}

/** `toggle_model_visibility`: edits one model or its reasoning level and repairs hidden defaults. */
export function toggleModelVisibility(model: ModelRef, effort: string | null, shown: boolean): Promise<null> {
  return call("toggle_model_visibility", { model, effort, shown });
}

/**
 * `set_provider_models_shown`: shows or hides every listed model of `provider` in one write. The
 * core refuses hiding the last shown models (`can_hide_all`) and repairs defaults that become hidden.
 */
export function setProviderModelsShown(provider: ProviderKind, shown: boolean): Promise<null> {
  return call("set_provider_models_shown", { provider, shown });
}

/**
 * `containment_status`: the protection new agent contexts of `provider` get, with what the provider
 * reports about its sandbox and integrations; only for a provider whose protection is checked on
 * request (`OnRequest`). It starts only the provider's metadata read (never a turn or the
 * enforcement probe), so the caller asks for it on a person's action. Cancellable under `operationId`.
 */
export function containmentStatus(
  provider: ProviderKind,
  operationId: string,
): Promise<ContainmentStatusView> {
  return call("containment_status", { provider, operation_id: operationId });
}

/** `provider_program`: whether `provider` is turned on and its chosen program. Reads a file only. */
export function providerProgram(provider: ProviderKind): Promise<ProviderProgram> {
  return call("provider_program", { provider });
}

/**
 * `save_provider_program`: saves whether `provider` is on and its program, keeping every other
 * setting; resolves with what was saved.
 */
export function saveProviderProgram(
  provider: ProviderKind,
  program: ProviderProgram,
): Promise<ProviderProgram> {
  return call("save_provider_program", { provider, program });
}

/**
 * `claude_code_commands`: the "Allow Claude Code to run commands" setting (on by default only
 * where commands are sandboxed) and whether this computer has the command sandbox. Reads a file
 * only.
 */
export function claudeCodeCommands(): Promise<ClaudeCodeCommands> {
  return call("claude_code_commands");
}

/** `save_claude_code_commands`: saves the setting; it applies from the next Claude Code turn. */
export function saveClaudeCodeCommands(enabled: boolean): Promise<null> {
  return call("save_claude_code_commands", { enabled });
}

/** `provider_web_access`: whether `provider`'s turns may use the web (on unless turned off). */
export function providerWebAccess(provider: ProviderKind): Promise<boolean> {
  return call("provider_web_access", { provider });
}

/** `save_provider_web_access`: saves it; it applies from the provider's next turn. */
export function saveProviderWebAccess(provider: ProviderKind, enabled: boolean): Promise<null> {
  return call("save_provider_web_access", { provider, enabled });
}

/** `provider_approvals`: who decides `provider`'s approval requests (ask unless changed) and the modes it offers. */
export function providerApprovals(provider: ProviderKind): Promise<ProviderApprovals> {
  return call("provider_approvals", { provider });
}

/**
 * `save_provider_approval_mode`: saves `mode`, refused when `provider` does not offer it. Ask and
 * full access apply to the next approval request; auto review applies from the provider's next turn.
 */
export function saveProviderApprovalMode(
  provider: ProviderKind,
  mode: ApprovalMode,
): Promise<ProviderApprovals> {
  return call("save_provider_approval_mode", { provider, mode });
}

/**
 * `choose_program_file`: the native file dialog for a program (a provider's executable or the
 * editor, named by `title`);
 * the chosen absolute path, or `null` when cancelled.
 */
export function chooseProgramFile(title?: string): Promise<string | null> {
  return call("choose_program_file", { title: title ?? null });
}

/**
 * `default_models`: the Discussions, prompt refiner and diagram repair choices, each with the
 * reasoning level its model offers in the latest discovery (SPEC-021 REQ-137.2). Starts no provider.
 */
export function defaultModels(): Promise<DefaultModels> {
  return call("default_models");
}

/** `save_inline_chat_defaults`: saves the default model and effort of new discussions. */
export function saveInlineChatDefaults(defaults: InlineChatDefaults): Promise<null> {
  return call("save_inline_chat_defaults", { defaults });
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
