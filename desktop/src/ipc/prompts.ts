import type {
  AgentPromptSettings,
  AgentPromptTemplates,
  PromptRefinementSettings,
  SkillCatalog,
} from "../generated/bindings";
import { call } from "./host";

/** `agent_prompt_settings`: the saved comment prompt templates, the defaults and the file's path. Starts no provider. */
export function agentPromptSettings(): Promise<AgentPromptSettings> {
  return call("agent_prompt_settings");
}

/** `save_agent_prompt_templates`: validates all three templates, then replaces the saved ones. */
export function saveAgentPromptTemplates(templates: AgentPromptTemplates): Promise<null> {
  return call("save_agent_prompt_templates", { templates });
}

/** `preview_agent_prompt`: the template rendered with a sample comment and example paths, by the core. */
export function previewAgentPrompt(template: string, comment: string): Promise<string> {
  return call("preview_agent_prompt", { template, comment });
}

/** `prompt_refinement_settings`: the saved refiner instructions and model (`null` until one is chosen). */
export function promptRefinementSettings(): Promise<PromptRefinementSettings> {
  return call("prompt_refinement_settings");
}

/** `save_prompt_refinement_settings`: replaces the instructions and the model together. */
export function savePromptRefinementSettings(settings: PromptRefinementSettings): Promise<null> {
  return call("save_prompt_refinement_settings", { settings });
}

/**
 * `discover_refinement_skills`: the skills the instructions can mention (personal ones, plus a
 * specification's project skills when `specificationId` is given). Cancellable under `operationId`.
 */
export function discoverRefinementSkills(
  operationId: string,
  specificationId: string | null,
): Promise<SkillCatalog> {
  return call("discover_refinement_skills", { operation_id: operationId, specification_id: specificationId });
}
