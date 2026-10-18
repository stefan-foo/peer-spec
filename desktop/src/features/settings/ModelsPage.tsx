import { type ReactElement, useCallback, useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice } from "../../components";
import type { DefaultModels, ModelDefault, ProviderKind } from "../../generated/bindings";
import {
  configureAgent,
  defaultModels,
  saveDiagramRepairDefaults,
  saveInlineChatDefaults,
} from "../../ipc/agentSettings";
import { agentConfiguration } from "../../ipc/composer";
import { describeFailure, hasHost } from "../../ipc/host";
import { updatePromptRefinementModel } from "../../ipc/prompts";
import { useAgentModels } from "../composer/AgentModels";
import { type ModelPair, updatedText } from "./agentChoice";
import { ModelDefaultRow } from "./ModelDefaultRow";
import { Searchable } from "./Searchable";
import { SettingsPage } from "./SettingsPage";
import { SettingsSection } from "./SettingsSection";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";

const discussionInfo = {
  title: "About the discussion default",
  details:
    "The default model and reasoning for new discussions. Each discussion keeps its own model, reasoning and mode. Changes in a discussion never change these defaults.",
};

const refinerInfo = {
  title: "About the prompt refiner",
  details:
    "The prompt refiner improves a draft prompt using the instructions on the Prompts page. Same as Discussions follows the app's Discussions model and reasoning for each new refinement.",
};

const diagramInfo = {
  title: "About diagram repair",
  details:
    "The Fix diagram button creates a diagram discussion and asks the agent to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal.",
};

/** What the Settings search matches the default models table and the models table by. */
const defaultModelsSearchTerms = [
  "Default models",
  "Refresh models",
  "Discussions",
  "Prompt refiner",
  "Diagram repair",
] as const;
const modelsSearchTerms = ["Models", "Reasoning", "Pickers"] as const;

/** What the Settings search matches the Models section by, besides its title. */
export const modelsPageSearchTerms: readonly string[] = [...defaultModelsSearchTerms, ...modelsSearchTerms];

/** The saved preference of a helper that follows the Discussions model (`null`) or names its own. */
function preferenceOf(pair: ModelPair | null): ModelDefault {
  return pair === null ? { kind: "inherit" } : { kind: "explicit", selection: pair };
}

/** The pair a preference names; `null` when it follows Discussions, `undefined` before it was read. */
function pairOf(preference: ModelDefault | undefined): ModelPair | null | undefined {
  return preference === undefined ? undefined : preference.kind === "inherit" ? null : preference.selection;
}

/** Props of {@link ModelsPage}. */
export interface ModelsPageProps {
  /** Opens the Providers page with that provider selected (the link of a provider that is off or not ready). */
  onOpenProvider: (provider: ProviderKind) => void;
}

/**
 * The Models page (SPEC-021 D1, D4): the default models (discussions, prompt refiner, diagram
 * repair) on top, then the models table of which models and levels the pickers show, grouped by
 * provider. One Refresh models asks every provider for its models again. Opening the page reads
 * saved files only; the models are the launch's discovery (SPEC-014 D12) until the person presses
 * Refresh models, and the page rendering never asks a provider for models. A model pair saves as
 * soon as either pop-up changes. Which providers run and how they sign in is the Providers page.
 */
export function ModelsPage({ onOpenProvider }: ModelsPageProps): ReactElement {
  const models = useAgentModels();
  const { setup, configurationSaved, noteFailure } = models;
  const [discussion, setDiscussion] = useState<ModelPair | null | undefined>(undefined);
  const [refiner, setRefiner] = useState<ModelDefault | undefined>(undefined);
  const [diagram, setDiagram] = useState<ModelDefault | undefined>(undefined);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  // Another window saved one of the model choices.
  const settingsRevision = useSettingsRevision(
    "InlineChatDefaults",
    "PromptRefinement",
    "DiagramRepairDefaults",
  );
  // A discovery can change the level a saved choice runs at, which the core reports.
  const setupRevision = useEntityRevision(entityKeys.agentSetup);

  const adoptDefaults = useCallback((defaults: DefaultModels): void => {
    setDiscussion(defaults.discussions);
    setRefiner(defaults.prompt_refiner);
    setDiagram(defaults.diagram_repair);
  }, []);

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    defaultModels().then(
      (defaults) => {
        if (current) adoptDefaults(defaults);
      },
      (error: unknown) => {
        if (current) setLoadFailure(`The saved models could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [settingsRevision, setupRevision, adoptDefaults]);

  const writeDiscussion = useCallback(
    async (pair: ModelPair): Promise<void> => {
      try {
        await configureAgent(pair);
        // The default model is saved even when the discussion default below fails to save.
        configurationSaved(await agentConfiguration());
        await saveInlineChatDefaults(pair);
        setDiscussion(pair);
      } catch (error: unknown) {
        noteFailure(error);
        throw error;
      }
    },
    [configurationSaved, noteFailure],
  );

  const writeRefiner = useCallback(async (pair: ModelPair | null): Promise<void> => {
    const preference = preferenceOf(pair);
    await updatePromptRefinementModel(preference);
    setRefiner(preference);
  }, []);

  const writeDiagram = useCallback(async (pair: ModelPair | null): Promise<void> => {
    const preference = preferenceOf(pair);
    await saveDiagramRepairDefaults(preference);
    setDiagram(preference);
  }, []);

  const available = setup?.available;
  const loaded = setup?.models ?? null;
  // The default pickers offer what the composers' pickers do.
  const shownModels = models.pickable?.models ?? null;

  const visibilitySaved = async (): Promise<void> => {
    const [defaults] = await Promise.all([defaultModels(), models.refreshPickable()]);
    adoptDefaults(defaults);
  };

  return (
    <SettingsPage title="Models">
      <Searchable terms={defaultModelsSearchTerms}>
        <SettingsSection
          title="Default models"
          description="The model and reasoning that new discussions and helpers use."
          actions={
            <>
              {models.discoveredAt !== null && (
                <span className="settings-caption">{updatedText(models.discoveredAt)}</span>
              )}
              {models.discovering ? <Button onClick={models.cancelDiscovery}>Cancel</Button> : null}
              <Button disabled={models.discovering} onClick={models.discover}>
                {models.discovering ? "Checking…" : "Refresh models"}
              </Button>
            </>
          }
        >
          {models.failure !== null && models.failure !== setup?.diagnostic && (
            <InlineNotice>{models.failure}</InlineNotice>
          )}
          {loaded === null && <p className="settings-caption">Refresh models to choose a model.</p>}
          {loaded !== null && loaded.length === 0 && available === true && (
            <p className="settings-caption">No models loaded. Refresh models to try again.</p>
          )}
          <div role="table" className="settings-table" aria-label="Default models">
            <div role="row" className="settings-table-head">
              <span role="columnheader">Used for</span>
              <span role="columnheader">Model</span>
              <span role="columnheader">Reasoning</span>
            </div>
            <ModelDefaultRow
              label="Discussions"
              info={discussionInfo}
              saved={discussion}
              models={shownModels}
              discovering={models.discovering}
              write={async (pair) => {
                if (pair === null) throw new Error("Choose a Discussions model.");
                await writeDiscussion(pair);
              }}
            />
            <ModelDefaultRow
              label="Prompt refiner"
              info={refinerInfo}
              saved={pairOf(refiner)}
              models={shownModels}
              discovering={models.discovering}
              write={writeRefiner}
              inherit
            />
            <ModelDefaultRow
              label="Diagram repair"
              info={diagramInfo}
              saved={pairOf(diagram)}
              models={shownModels}
              discovering={models.discovering}
              write={writeDiagram}
              inherit
            />
          </div>
          {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
        </SettingsSection>
      </Searchable>
      <Searchable terms={modelsSearchTerms}>
        <ModelVisibilitySettings
          picker={models.pickable}
          providers={setup?.providers}
          onSaved={visibilitySaved}
          onOpenProvider={onOpenProvider}
        />
      </Searchable>
    </SettingsPage>
  );
}
