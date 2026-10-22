import type { AgentModel, ModelRef } from "../../generated/bindings";
import { agentModelKey, modelKey } from "../settings/agentChoice";
import type { AgentModelsState } from "./AgentModels";
import type { ComposerSnapshot } from "./composerSession";

/** The model a composer's next message uses: the choice, and the advertised model it names when there is one. */
export interface SelectedModel {
  chosen: ModelRef | null;
  advertised: AgentModel | undefined;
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
  const key = chosen === null ? null : modelKey(chosen);
  const advertised =
    key === null ? undefined : models.pickable?.models.find((model) => agentModelKey(model) === key);
  return { chosen, advertised };
}
