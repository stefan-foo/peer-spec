import type { PopUpOption } from "../../components";
import type { AgentConfiguration, AgentModel, AgentSetup, ModelRef } from "../../generated/bindings";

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

/** "high" becomes "High". */
export function capitalized(value: string): string {
  return value === "" ? value : `${value.charAt(0).toUpperCase()}${value.slice(1)}`;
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
 * What the pop-ups of a choice show. The saved choice is never silently replaced: a model the
 * advertised list lacks stays selected as "{id} (saved, unavailable)", and before any discovery
 * (`models` is `null`) the saved model is shown as it is, because nothing says yet that it is gone.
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
      effortOptions: [{ value: unsetValue, label: "Choose reasoning", disabled: true }],
      effortValue: unsetValue,
      unavailable: false,
    };
  }
  const key = modelKey(saved.model);
  const found = models?.find((model) => agentModelKey(model) === key);
  if (found === undefined) {
    const unavailable = models !== null;
    const label = unavailable ? `${saved.model.model_id} (saved, unavailable)` : saved.model.model_id;
    return {
      modelOptions: [{ value: key, label }, ...listed],
      modelValue: key,
      effortOptions: [{ value: saved.reasoning_effort, label: capitalized(saved.reasoning_effort) }],
      effortValue: saved.reasoning_effort,
      unavailable,
    };
  }
  const efforts: PopUpOption<string>[] = found.reasoning_efforts.map((effort) => ({
    value: effort,
    label: capitalized(effort),
  }));
  if (!found.reasoning_efforts.includes(saved.reasoning_effort)) {
    efforts.unshift({
      value: saved.reasoning_effort,
      label: `${capitalized(saved.reasoning_effort)} (saved, unavailable)`,
    });
  }
  return {
    modelOptions: listed,
    modelValue: key,
    effortOptions: efforts,
    effortValue: saved.reasoning_effort,
    unavailable: false,
  };
}

/** Choosing a model resets the effort to that model's default, so the pair is always valid. */
export function pairForModel(models: readonly AgentModel[], key: string): ModelPair | undefined {
  const model = models.find((candidate) => agentModelKey(candidate) === key);
  if (model === undefined) return undefined;
  return {
    model: { provider: model.provider, model_id: model.id },
    reasoning_effort: model.default_reasoning_effort,
  };
}

/**
 * The default model of new discussions as Settings shows it: the saved discussion defaults, else
 * the provider selection's model (which the native app wrote beside them). `undefined` while
 * either is unknown, `null` when nothing is saved.
 */
export function discussionChoice(
  file: ModelPair | null | undefined,
  configuration: AgentConfiguration | null | undefined,
): ModelPair | null | undefined {
  if (file !== undefined && file !== null) return file;
  if (file === undefined || configuration === undefined) return undefined;
  if (configuration === null) return null;
  return { model: configuration.model, reasoning_effort: configuration.reasoning_effort };
}

/** The switches of the saved provider selection. */
export type IntegrationField =
  "mcp_servers_enabled" | "plugins_enabled" | "skills_enabled" | "debug_diagnostics";

/**
 * The state of a switch. The core serialises every switch; an absent one is read as the core's own
 * default when it deserialises (integrations on, diagnostics off).
 */
export function integrationValue(configuration: AgentConfiguration, field: IntegrationField): boolean {
  return configuration[field] ?? field !== "debug_diagnostics";
}

/** `configuration` with every switch explicit. */
function explicit(configuration: AgentConfiguration): AgentConfiguration {
  return {
    executable_path: configuration.executable_path,
    model: configuration.model,
    reasoning_effort: configuration.reasoning_effort,
    mcp_servers_enabled: integrationValue(configuration, "mcp_servers_enabled"),
    plugins_enabled: integrationValue(configuration, "plugins_enabled"),
    skills_enabled: integrationValue(configuration, "skills_enabled"),
    debug_diagnostics: integrationValue(configuration, "debug_diagnostics"),
  };
}

/** `configuration` with one switch set and every switch explicit. */
export function withIntegration(
  configuration: AgentConfiguration,
  field: IntegrationField,
  value: boolean,
): AgentConfiguration {
  return { ...explicit(configuration), [field]: value };
}

/**
 * The provider selection that saves `pair` as the default model. An existing selection keeps its
 * executable path and switches; the first one starts from the resolved executable of the last
 * discovery and the core's defaults, as the native app does.
 */
export function selectionWithDefault(
  saved: AgentConfiguration | null,
  setup: AgentSetup,
  pair: ModelPair,
): AgentConfiguration {
  const base: AgentConfiguration = saved ?? {
    executable_path: setup.executable_path,
    model: pair.model,
    reasoning_effort: pair.reasoning_effort,
  };
  return { ...explicit(base), model: pair.model, reasoning_effort: pair.reasoning_effort };
}

/** "Updated 14:02": when the models were last loaded, in the person's locale. */
export function updatedText(at: Date, locale?: string): string {
  return `Updated ${at.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })}`;
}
