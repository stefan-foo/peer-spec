import type { PopUpOption } from "../../components";
import type { AgentModel, AgentSwitches, CodexSettings, ModelRef } from "../../generated/bindings";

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
 * A reasoning effort as every picker words it: "high" becomes "High", and the provider's `xhigh`
 * reads "Very high" (the prototype's label), so the chip, the menu, the defaults and the models
 * table agree.
 */
export function reasoningLabel(effort: string): string {
  if (effort === "xhigh") return "Very high";
  return effort === "" ? effort : `${effort.charAt(0).toUpperCase()}${effort.slice(1)}`;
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
 * What the pop-ups show. Unlisted saved choices get a placeholder and warning, keeping hidden
 * models and levels out of the options. Before discovery the saved choice can still be displayed.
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
  const found = models?.find((model) => agentModelKey(model) === key);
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
  const efforts: PopUpOption<string>[] = found.reasoning_efforts.map((effort) => ({
    value: effort,
    label: reasoningLabel(effort),
  }));
  if (!found.reasoning_efforts.includes(saved.reasoning_effort)) {
    efforts.unshift({ value: unsetValue, label: "Choose…", disabled: true });
  }
  return {
    modelOptions: listed,
    modelValue: key,
    effortOptions: efforts,
    effortValue: found.reasoning_efforts.includes(saved.reasoning_effort)
      ? saved.reasoning_effort
      : unsetValue,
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

/** Codex's integration switches, saved in its own section (`[provider.codex]`). */
export type CodexSwitchField = "mcp_servers_enabled" | "plugins_enabled" | "skills_enabled";

/**
 * The switches the Safety section shows together: the shared ones (`[provider]`, diagnostics) and
 * Codex's integration switches.
 */
export type ProviderSwitches = AgentSwitches & Pick<CodexSettings, CodexSwitchField>;

/** One switch of {@link ProviderSwitches}. */
export type SwitchField = keyof ProviderSwitches;

/** The switches the Safety section shows, from the saved shared switches and Codex's section. */
export function providerSwitches(shared: AgentSwitches, codex: CodexSettings): ProviderSwitches {
  return {
    debug_diagnostics: shared.debug_diagnostics,
    mcp_servers_enabled: codex.mcp_servers_enabled,
    plugins_enabled: codex.plugins_enabled,
    skills_enabled: codex.skills_enabled,
  };
}

/** Whether `field` is saved in Codex's section rather than with the shared switches. */
export function isCodexSwitch(field: SwitchField): field is CodexSwitchField {
  return field !== "debug_diagnostics";
}

/** `switches` with one switch set. */
export function withSwitch<T extends object>(switches: T, field: keyof T, value: boolean): T {
  return { ...switches, [field]: value };
}

/** "Updated 14:02": when the models were last loaded, in the person's locale. */
export function updatedText(at: Date, locale?: string): string {
  return `Updated ${at.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })}`;
}
