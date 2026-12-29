import type { AgentModel, ModelRef } from "../../generated/bindings";
import { advertisedModel } from "../settings/agentChoice";
import type { AgentModelsState } from "./AgentModels";
import type { ComposerSnapshot } from "./composerSession";

/** The model a composer's next message uses: the choice, and the advertised model it names when there is one. */
export interface SelectedModel {
  chosen: ModelRef | null;
  advertised: AgentModel | undefined;
}

/** A model's name as the picker shows it, else its identifier. */
export function modelName(model: ModelRef, models: Pick<AgentModelsState, "pickable">): string {
  return advertisedModel(models.pickable?.models, model)?.display_name ?? model.model_id;
}

/**
 * The selected model as the core's answer or the choices name it, in that order: the core's selection for the
 * choices shown, the discussion's own choice, then the Settings default. Both the model chip and what a send says
 * about the model read it here.
 */
export function selectedModel(
  snapshot: Pick<ComposerSnapshot, "state" | "model">,
  models: Pick<AgentModelsState, "configuration" | "pickable">,
): SelectedModel {
  const chosen =
    snapshot.state?.selection?.model ?? snapshot.model?.model ?? models.configuration?.model ?? null;
  const advertised = chosen === null ? undefined : advertisedModel(models.pickable?.models, chosen);
  return { chosen, advertised };
}
