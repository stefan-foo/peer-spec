import type {
  AgentConfiguration,
  AgentSwitches,
  AgentTalkPolicy,
  AgentTalkSettings,
  ClaudeCodeCommands,
  ClaudeCodeSettings,
  ModelDefault,
  ModelPickerState,
  ModelRef,
  CodexSettings,
  ContainmentStatusView,
  InlineChatDefaults,
} from "../generated/bindings";
import { agentConfiguration } from "./composer";
import { call } from "./host";

/**
 * `configure_agent`: validates the provider selection against the models its provider advertises
 * (a real discovery, never a turn) and saves it. `agent_configuration` and `discover_agent` are in
 * `composer.ts`, shared with the composers.
 */
export function configureAgent(configuration: AgentConfiguration): Promise<null> {
  return call("configure_agent", { configuration });
}

/** `agent_switches`: the saved provider switches, which exist without a default model. */
export function agentSwitches(): Promise<AgentSwitches> {
  return call("agent_switches");
}

/**
 * `save_agent_switches`: saves the provider switches. It needs no default model and starts no
 * discovery; the saved model selection is kept.
 */
export function saveAgentSwitches(switches: AgentSwitches): Promise<null> {
  return call("save_agent_switches", { switches });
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
 * `containment_status`: the protection new agent contexts get, with what Codex reports about its
 * sandbox and integrations. It starts only Codex's metadata read (never a turn or the enforcement
 * probe), so the caller asks for it on a person's action. Cancellable under `operationId`.
 */
export function containmentStatus(operationId: string): Promise<ContainmentStatusView> {
  return call("containment_status", { operation_id: operationId });
}

/** `claude_code_settings`: Claude Code's saved section (turned on, optional path). Reads a file only. */
export function claudeCodeSettings(): Promise<ClaudeCodeSettings> {
  return call("claude_code_settings");
}

/** `save_claude_code_settings`: saves Claude Code's section; the Codex selection and switches are kept. */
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

/** `codex_settings`: Codex's saved settings (turned on, optional path). Reads a file only. */
export function codexSettings(): Promise<CodexSettings> {
  return call("codex_settings");
}

/** `save_codex_settings`: saves Codex's settings; the model selection, switches and Claude Code are kept. */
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

/** The tail of the queued {@link updateAgentConfiguration} and {@link updateAgentSwitches} calls. */
let configurationUpdates: Promise<unknown> = Promise.resolve();

/** Runs `task` after every update queued before it; its own failure goes to its caller only. */
function serialized<T>(task: () => Promise<T>): Promise<T> {
  const update = configurationUpdates.then(task);
  // The queue only orders the updates; each caller still receives its own failure.
  configurationUpdates = update.catch(() => undefined);
  return update;
}

/**
 * Changes part of the saved provider selection: reads it (`null` when none is saved) with the
 * saved switches, applies `change` and saves the result with {@link configureAgent}, because the
 * core replaces the whole selection (including the switches). Updates run one at a time, so two
 * settings changed in quick succession cannot both read the same selection and the later save undo
 * the earlier one. Resolves with the saved selection.
 */
export function updateAgentConfiguration(
  change: (saved: AgentConfiguration | null, switches: AgentSwitches) => AgentConfiguration,
): Promise<AgentConfiguration> {
  return serialized(async () => {
    const [saved, switches] = await Promise.all([agentConfiguration(), agentSwitches()]);
    const next = change(saved, switches);
    await configureAgent(next);
    return next;
  });
}

/**
 * Changes the saved provider switches: reads them, applies `change` and saves them with
 * {@link saveAgentSwitches}, in the same queue as {@link updateAgentConfiguration}, so a switch
 * and a model saved together never undo each other. Resolves with the saved switches.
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
