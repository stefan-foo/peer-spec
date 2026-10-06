import type { AgentConfiguration, InlineChatDefaults } from "../generated/bindings";
import { call } from "./host";

/**
 * `configure_agent`: validates the provider selection against the models its provider advertises
 * (a real discovery, never a turn) and saves it. `agent_configuration` and `discover_agent` are in
 * `composer.ts`, shared with the composers.
 */
export function configureAgent(configuration: AgentConfiguration): Promise<null> {
  return call("configure_agent", { configuration });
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
