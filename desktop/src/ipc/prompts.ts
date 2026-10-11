import type {
  AgentPromptSettings,
  AgentPromptTemplates,
  InlineChatDefaults,
  PromptRefinementSettings,
  SkillCatalog,
} from "../generated/bindings";
import { specificationOwner } from "./composer";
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

/** The tail of the queued {@link updatePromptRefinementModel} calls. */
let refinementModelUpdates: Promise<unknown> = Promise.resolve();

/**
 * Changes the refiner's model and effort only: reads the saved settings and saves them with the new
 * model and the saved instructions, because the core replaces both together. Updates run one at a
 * time, so overlapping changes cannot save an older copy of the instructions.
 */
export function updatePromptRefinementModel(model: InlineChatDefaults): Promise<void> {
  const update = refinementModelUpdates.then(async () => {
    const saved = await promptRefinementSettings();
    await savePromptRefinementSettings({ instructions: saved.instructions, model });
  });
  // The queue only orders the updates; each caller still receives its own failure.
  refinementModelUpdates = update.catch(() => undefined);
  return update;
}

/**
 * `discover_refinement_skills`: the skills the instructions can mention (personal ones, plus a
 * specification's project skills when `specificationId` is given). Cancellable under `operationId`.
 */
export function discoverRefinementSkills(
  operationId: string,
  specificationId: string | null,
): Promise<SkillCatalog> {
  return call("discover_refinement_skills", {
    operation_id: operationId,
    owner: specificationId === null ? null : specificationOwner(specificationId),
  });
}
