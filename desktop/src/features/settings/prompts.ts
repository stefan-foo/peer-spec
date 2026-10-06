import type { AgentPromptTemplates, PromptRefinementSettings } from "../../generated/bindings";

/** The comment actions whose wording is edited, in Swift's order and wording. */
export type PromptAction = "ask" | "request_edit" | "steer";

export const promptActions: ReadonlyArray<{ value: PromptAction; label: string }> = [
  { value: "ask", label: "Ask" },
  { value: "request_edit", label: "Request edit" },
  { value: "steer", label: "Steer" },
];

/** The comment the sample preview renders into a template (Swift's sample). */
export const sampleComment = "Explain how this behavior works.";

/** Whether two sets of templates say the same; a draft equal to the saved templates is not dirty. */
export function templatesEqual(a: AgentPromptTemplates, b: AgentPromptTemplates): boolean {
  return a.ask === b.ask && a.request_edit === b.request_edit && a.steer === b.steer;
}

/** The templates with one action's wording replaced. */
export function withTemplate(
  templates: AgentPromptTemplates,
  action: PromptAction,
  text: string,
): AgentPromptTemplates {
  return { ...templates, [action]: text };
}

/** Why refiner instructions cannot be saved yet; the model is chosen on the Agent page. */
export const refinerModelRequired =
  "Choose a model for the prompt refiner on the Agent page, then save these instructions.";

/**
 * The refiner settings to save for edited `instructions`. The core saves instructions and model as
 * one value, so the model comes from `current` (read just before saving, not from when the page
 * opened). Without a model the core would store instructions that no refinement can use, and Swift
 * blocked that save too, so this refuses with the reason instead.
 */
export function refinementToSave(
  current: PromptRefinementSettings,
  instructions: string,
): PromptRefinementSettings {
  if (current.model === null) {
    throw new Error(refinerModelRequired);
  }
  return { instructions, model: current.model };
}
