import type { PopUpOption } from "../../components";
import { capitalize } from "../../components/capitalize";
import { timeOfDay } from "../../components/localTime";
import type { AgentModel, ModelRef } from "../../generated/bindings";

/** A model and its reasoning effort: one choice, always saved together (the proposal's save rules). */
export interface ModelPair {
  model: ModelRef;
  reasoning_effort: string;
}

/** The value of a pop-up that holds nothing yet. */
export const unsetValue = "";

/** One model across providers: the provider and its identifier, so equal identifiers never merge. */
export function modelKey(model: ModelRef): string {
  return `${model.provider}:${model.model_id}`;
}

/** The pop-up value of an advertised model; equal to {@link modelKey} of the reference that names it. */
export function agentModelKey(model: AgentModel): string {
  return modelKey({ provider: model.provider, model_id: model.id });
}

/**
 * The advertised model a choice names: by its identifier, or by the full identifier an alias
 * resolves to (a choice saved as "claude-sonnet-5-5" is the listed "sonnet"). `undefined` when the
 * provider does not advertise it, or before any list is known.
 */
export function advertisedModel(
  models: readonly AgentModel[] | null | undefined,
  choice: ModelRef,
): AgentModel | undefined {
  return models?.find(
    (model) =>
      model.provider === choice.provider &&
      (model.id === choice.model_id || model.resolved_id === choice.model_id),
  );
}

/**
 * A reasoning effort as every picker words it: "high" becomes "High", and the provider's `xhigh`
 * reads "Very high" (the prototype's label), so the chip, the menu, the defaults and the models
 * table agree.
 */
export function reasoningLabel(effort: string): string {
  if (effort === "xhigh") return "Very high";
  return capitalize(effort);
}

/** OpenCode retains a no-override value internally for models that have no reasoning setting. */
export function hasReasoningLevels(model: AgentModel): boolean {
  return model.provider !== "opencode" || model.reasoning_efforts.some((level) => level !== "default");
}

/** The two pop-ups of a model choice: what they list and show. */
export interface ChoiceView {
  modelOptions: PopUpOption<string>[];
  modelValue: string;
  effortOptions: PopUpOption<string>[];
  effortValue: string;
  /** The saved model is not among the models Codex advertised. */
  unavailable: boolean;
}

/**
 * What the pop-ups show. `saved` is the choice as the core reports it, with the level its model
 * offers. An unlisted saved model gets a placeholder and warning, keeping hidden models out of the
 * options. Before discovery the saved choice can still be displayed.
 */
export function describeChoice(saved: ModelPair | null, models: readonly AgentModel[] | null): ChoiceView {
  const listed: PopUpOption<string>[] = (models ?? []).map((model) => ({
    value: agentModelKey(model),
    label: model.display_name,
  }));
  if (saved === null) {
    return {
      modelOptions: [{ value: unsetValue, label: "Choose a model", disabled: true }, ...listed],
      modelValue: unsetValue,
      effortOptions: [{ value: unsetValue, label: "Choose…", disabled: true }],
      effortValue: unsetValue,
      unavailable: false,
    };
  }
  const key = modelKey(saved.model);
  const found = advertisedModel(models, saved.model);
  if (found === undefined) {
    const unavailable = models !== null;
    const label = unavailable ? `${saved.model.model_id} (saved, unavailable)` : saved.model.model_id;
    return {
      modelOptions:
        models === null
          ? [{ value: key, label }]
          : [{ value: unsetValue, label: "Choose a model", disabled: true }, ...listed],
      modelValue: models === null ? key : unsetValue,
      effortOptions:
        models === null
          ? [{ value: saved.reasoning_effort, label: reasoningLabel(saved.reasoning_effort) }]
          : [{ value: unsetValue, label: "—", disabled: true }],
      effortValue: models === null ? saved.reasoning_effort : unsetValue,
      unavailable,
    };
  }
  return {
    modelOptions: listed,
    modelValue: agentModelKey(found),
    effortOptions: (hasReasoningLevels(found) ? found.reasoning_efforts : []).map((effort) => ({
      value: effort,
      label: reasoningLabel(effort),
    })),
    effortValue: saved.reasoning_effort,
    unavailable: false,
  };
}

/**
 * The level a model chosen in a menu starts at: `current` when that model offers it, else the
 * model's default (SPEC-021 REQ-137.2). The core reports the level a saved choice runs at; this is
 * only the menu's choice of the next pair to save.
 */
export function levelForChosenModel(model: AgentModel, current: string): string {
  return model.reasoning_efforts.includes(current) ? current : model.default_reasoning_effort;
}

/** "Updated 14:02": when the models were last loaded, in the person's locale. */
export function updatedText(at: Date, locale?: string): string {
  return `Updated ${timeOfDay(at, locale)}`;
}
