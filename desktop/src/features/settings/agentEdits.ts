import type { AgentModel, ConflictPolicy, EditingOptions, ModelRef } from "../../generated/bindings";

/**
 * The choices of the Agent edits page as values and pure rules over `EditingOptions`, so the page
 * only presents them. The core owns the options and their validation; these helpers only decide
 * which values the controls offer and which pair of fields a model choice writes.
 */

/** The conflict handling choices in Swift's order and wording. */
export const conflictChoices: ReadonlyArray<{ value: ConflictPolicy; label: string }> = [
  { value: "CurrentBehavior", label: "Review changed targets" },
  { value: "CleanMerge", label: "Merge independent changes" },
  { value: "ReconcileOverlap", label: "Merge and reconcile overlap" },
];

/** The inactivity presets in minutes; 0 is disabled (stored as `null`). */
const idlePresets: ReadonlyArray<{ minutes: number; label: string }> = [
  { minutes: 0, label: "Disabled" },
  { minutes: 10, label: "10 minutes" },
  { minutes: 60, label: "1 hour" },
];

/** The inactivity choices: the presets, then the saved custom value when it is none of them. */
export function idleChoices(minutes: number | null): ReadonlyArray<{ value: string; label: string }> {
  const choices = idlePresets.map((preset) => ({ value: String(preset.minutes), label: preset.label }));
  if (minutes !== null && !idlePresets.some((preset) => preset.minutes === minutes)) {
    choices.push({ value: String(minutes), label: `${String(minutes)} minutes` });
  }
  return choices;
}

/** The value of the inactivity pop-up for the saved minutes. */
export function idleValue(minutes: number | null | undefined): string {
  return String(minutes ?? 0);
}

/** The saved minutes for a pop-up value; disabled is `null`, as the core stores it. */
export function idleMinutes(value: string): number | null {
  const minutes = Number(value);
  return minutes === 0 ? null : minutes;
}

/** The worker's model and reasoning effort, which the core accepts only together or not at all. */
export interface WorkerSelection {
  model: ModelRef | null;
  reasoning: string | null;
}

/** What the options say about the worker; a lone model or effort is invalid data and is not hidden. */
export function workerSelectionOf(options: EditingOptions): WorkerSelection {
  return { model: options.worker_model, reasoning: options.worker_reasoning };
}

/** The options with `selection` written into both worker fields. */
export function withWorker(options: EditingOptions, selection: WorkerSelection): EditingOptions {
  return { ...options, worker_model: selection.model, worker_reasoning: selection.reasoning };
}

/** A model's identity as a pop-up value. */
export function modelKey(model: ModelRef): string {
  return `${model.provider}/${model.model_id}`;
}

/** The pop-up value of an advertised model; equal to {@link modelKey} of the reference that names it. */
export function advertisedKey(model: AgentModel): string {
  return modelKey({ provider: model.provider, model_id: model.id });
}

/** Same as discussions: no worker override. */
export const sameAsDiscussions = "";

/** Choosing a model takes its default effort; choosing none clears both fields. */
export function selectionForModel(model: AgentModel | null): WorkerSelection {
  return model === null
    ? { model: null, reasoning: null }
    : { model: { provider: model.provider, model_id: model.id }, reasoning: model.default_reasoning_effort };
}

/** The pop-up entries of the worker model: none, the discovered models, and the saved one when it is not among them. */
export function workerModelChoices(
  saved: ModelRef | null,
  models: ReadonlyArray<AgentModel> | null,
): ReadonlyArray<{ value: string; label: string }> {
  const choices = [{ value: sameAsDiscussions, label: "Same as discussions" }];
  for (const model of models ?? []) {
    choices.push({
      value: advertisedKey(model),
      label: model.display_name,
    });
  }
  if (saved !== null && !choices.some((choice) => choice.value === modelKey(saved))) {
    // Before the models are loaded nothing is known about it; afterwards the provider does not offer it.
    choices.push({
      value: modelKey(saved),
      label: models === null ? `${saved.model_id} (saved)` : `Unavailable: ${saved.model_id}`,
    });
  }
  return choices;
}

/** The pop-up entries of the worker reasoning: the model's efforts, and the saved one when it is not among them. */
export function workerReasoningChoices(
  efforts: ReadonlyArray<string> | null,
  saved: string,
): ReadonlyArray<{ value: string; label: string }> {
  const choices = (efforts ?? []).map((effort) => ({ value: effort, label: capitalized(effort) }));
  if (!choices.some((choice) => choice.value === saved)) {
    choices.push({ value: saved, label: `${capitalized(saved)} (saved)` });
  }
  return choices;
}

function capitalized(value: string): string {
  return value.charAt(0).toUpperCase() + value.slice(1);
}
