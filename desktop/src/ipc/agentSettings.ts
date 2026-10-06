import type { AgentConfiguration, InlineChatDefaults } from "../generated/bindings";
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

/** The tail of the queued {@link updateAgentConfiguration} calls. */
let configurationUpdates: Promise<unknown> = Promise.resolve();

/**
 * Changes part of the saved provider selection: reads it (`null` when none is saved), applies
 * `change` and saves the result with {@link configureAgent}, because the core replaces the whole
 * selection. Updates run one at a time, so two settings changed in quick succession cannot both
 * read the same selection and the later save undo the earlier one. Resolves with the saved
 * selection.
 */
export function updateAgentConfiguration(
  change: (saved: AgentConfiguration | null) => AgentConfiguration,
): Promise<AgentConfiguration> {
  const update = configurationUpdates.then(async () => {
    const next = change(await agentConfiguration());
    await configureAgent(next);
    return next;
  });
  // The queue only orders the updates; each caller still receives its own failure.
  configurationUpdates = update.catch(() => undefined);
  return update;
}

/** `inline_chat_defaults`: the saved default model of new discussions; `null` when none is saved. */
export function inlineChatDefaults(): Promise<InlineChatDefaults | null> {
  return call("inline_chat_defaults");
}

/** `save_inline_chat_defaults`: saves the default model and effort of new discussions. */
export function saveInlineChatDefaults(defaults: InlineChatDefaults): Promise<null> {
  return call("save_inline_chat_defaults", { defaults });
}

/** `diagram_repair_defaults`: the saved model of diagram repair; `null` leaves the action unconfigured. */
export function diagramRepairDefaults(): Promise<InlineChatDefaults | null> {
  return call("diagram_repair_defaults");
}

/** `save_diagram_repair_defaults`: saves the model and effort of diagram repair. */
export function saveDiagramRepairDefaults(defaults: InlineChatDefaults): Promise<null> {
  return call("save_diagram_repair_defaults", { defaults });
}
