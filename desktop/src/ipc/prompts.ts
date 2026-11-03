import type { ModelDefault, PromptRefinementSettings } from "../generated/bindings";
import { call } from "./host";

/** `agent_instructions`: the text sent ahead of every message to the agent; empty when none is saved. Starts no provider. */
export function agentInstructions(): Promise<string> {
  return call("agent_instructions");
}

/** `save_agent_instructions`: replaces the instructions; they apply from the next message. */
export function saveAgentInstructions(instructions: string): Promise<null> {
  return call("save_agent_instructions", { instructions });
}

/** `prompt_refinement_settings`: the refiner's inherit/explicit model preference. */
export function promptRefinementSettings(): Promise<PromptRefinementSettings> {
  return call("prompt_refinement_settings");
}

/** `save_prompt_refinement_settings`: replaces the refiner's model. */
export function savePromptRefinementSettings(settings: PromptRefinementSettings): Promise<null> {
  return call("save_prompt_refinement_settings", { settings });
}

/** Changes the refiner's model and effort. */
export function updatePromptRefinementModel(model: ModelDefault): Promise<void> {
  return savePromptRefinementSettings({ model }).then(() => undefined);
}
