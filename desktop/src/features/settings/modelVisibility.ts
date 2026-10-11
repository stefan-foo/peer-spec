import type { AgentModel, ModelRef, ModelVisibility } from "../../generated/bindings";
import { type ModelPair, agentModelKey, modelKey } from "./agentChoice";

/**
 * The model choices the pickers offer (REQ-094.4, D12): the discovered models narrowed by the saved
 * visibility. The core stores the visibility and refuses to save an empty list; discovery decides
 * what exists, so this intersects the two.
 */
export interface PickableModels {
  /** The models the pickers list, each with only its shown reasoning levels. */
  models: readonly AgentModel[];
  /**
   * The saved visibility leaves nothing to offer from the discovered models (the shown models are
   * no longer reported, or none of them has a shown level), so `models` is every discovered model.
   * Settings says so; the pickers are never left empty by it.
   */
  fallback: boolean;
}

/** `model` with only the shown levels, `null` when it has none. */
function narrowedModel(model: AgentModel, shownEfforts: ReadonlySet<string> | null): AgentModel | null {
  const efforts =
    shownEfforts === null
      ? model.reasoning_efforts
      : model.reasoning_efforts.filter((effort) => shownEfforts.has(effort));
  const [first] = efforts;
  if (first === undefined) return null;
  return {
    ...model,
    reasoning_efforts: efforts,
    default_reasoning_effort: efforts.includes(model.default_reasoning_effort)
      ? model.default_reasoning_effort
      : first,
  };
}

/** The discovered `models` narrowed by `visibility`; `null` lists offer everything. */
export function applyVisibility(models: readonly AgentModel[], visibility: ModelVisibility): PickableModels {
  const shownKeys = visibility.shown_models === null ? null : new Set(visibility.shown_models.map(modelKey));
  const shownEfforts =
    visibility.shown_reasoning_efforts === null ? null : new Set(visibility.shown_reasoning_efforts);
  const narrowed = models
    .filter((model) => shownKeys === null || shownKeys.has(agentModelKey(model)))
    .map((model) => narrowedModel(model, shownEfforts))
    .filter((model): model is AgentModel => model !== null);
  if (narrowed.length === 0 && models.length > 0) return { models, fallback: true };
  return { models: narrowed, fallback: false };
}

/** What the Advanced table shows checked, over the discovered models. */
export interface VisibilityView {
  /** The reasoning levels of all discovered models, in discovery order, each once. */
  efforts: readonly string[];
  /** Keys of the shown models ({@link agentModelKey}). */
  shownModels: ReadonlySet<string>;
  shownEfforts: ReadonlySet<string>;
  /** The saved visibility offers nothing discovered, so everything is shown ({@link PickableModels.fallback}). */
  fallback: boolean;
}

/** The checked state of the Advanced table for `visibility` over the discovered `models`. */
export function visibilityView(models: readonly AgentModel[], visibility: ModelVisibility): VisibilityView {
  const efforts = [...new Set(models.flatMap((model) => model.reasoning_efforts))];
  const { fallback } = applyVisibility(models, visibility);
  const shownKeys =
    visibility.shown_models === null || fallback ? null : new Set(visibility.shown_models.map(modelKey));
  const shownEfforts =
    visibility.shown_reasoning_efforts === null || fallback
      ? null
      : new Set(visibility.shown_reasoning_efforts);
  return {
    efforts,
    shownModels: new Set(models.map(agentModelKey).filter((key) => shownKeys === null || shownKeys.has(key))),
    shownEfforts: new Set(efforts.filter((effort) => shownEfforts === null || shownEfforts.has(effort))),
    fallback,
  };
}

/**
 * The visibility to save after turning one model (`model`, its key) or one level (`effort`) on or
 * off in `view`. Showing every discovered choice is saved as "all" (`null`), so models discovered
 * later appear on their own.
 */
export function toggledVisibility(
  models: readonly AgentModel[],
  view: VisibilityView,
  change: { model: string; shown: boolean } | { effort: string; shown: boolean },
): ModelVisibility {
  const shownModels = new Set(view.shownModels);
  const shownEfforts = new Set(view.shownEfforts);
  if ("model" in change) {
    if (change.shown) shownModels.add(change.model);
    else shownModels.delete(change.model);
  } else if (change.shown) {
    shownEfforts.add(change.effort);
  } else {
    shownEfforts.delete(change.effort);
  }
  const refs: ModelRef[] = models
    .filter((model) => shownModels.has(agentModelKey(model)))
    .map((model) => ({ provider: model.provider, model_id: model.id }));
  const efforts = view.efforts.filter((effort) => shownEfforts.has(effort));
  return {
    shown_models: refs.length === models.length ? null : refs,
    shown_reasoning_efforts: efforts.length === view.efforts.length ? null : efforts,
  };
}

/** Whether a visibility edit keeps a shown model and at least one supported level for each shown model. */
export function canToggleVisibility(
  models: readonly AgentModel[],
  view: VisibilityView,
  change: Parameters<typeof toggledVisibility>[2],
): boolean {
  const next = toggledVisibility(models, view, change);
  const narrowed = applyVisibility(models, next);
  const shownCount = next.shown_models?.length ?? models.length;
  return !narrowed.fallback && shownCount > 0 && narrowed.models.length === shownCount;
}

/**
 * The first shown choice, which a saved default moves to when its model or level becomes hidden
 * (proposal 6.6); `null` when `saved` is still offered.
 */
export function defaultAfterHiding(saved: ModelPair, pickable: readonly AgentModel[]): ModelPair | null {
  const key = modelKey(saved.model);
  const current = pickable.find((model) => agentModelKey(model) === key);
  if (current?.reasoning_efforts.includes(saved.reasoning_effort) === true) return null;
  const first = pickable[0];
  const effort = first?.reasoning_efforts[0];
  if (first === undefined || effort === undefined) return null;
  return {
    model: { provider: first.provider, model_id: first.id },
    reasoning_effort: effort,
  };
}
