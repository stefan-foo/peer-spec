import type { AgentPromptTemplates, PromptRefinementSettings } from "../../generated/bindings";

/** The templates whose wording is edited: `/ask` messages, ordinary messages to the agent, and Steer. */
export type PromptAction = "ask" | "request_edit" | "steer";

export const promptActions: ReadonlyArray<{ value: PromptAction; label: string }> = [
  { value: "ask", label: "/ask messages" },
  { value: "request_edit", label: "Messages to your agent" },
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

/**
 * The refiner settings to save for edited `instructions`. The core saves instructions and model as
 * one value, so the model comes from `current` (read just before saving, not from when the page
 * opened). Inheritance remains inheritance when instructions change.
 */
export function refinementToSave(
  current: PromptRefinementSettings,
  instructions: string,
): PromptRefinementSettings {
  return { instructions, model: current.model };
}
