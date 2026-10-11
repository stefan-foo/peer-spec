import { type ReactElement, useCallback, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InfoButton, InlineNotice } from "../../components";
import type {
  ClaudeCodeSettings,
  CodexSettings,
  ModelVisibility,
  ProviderKind,
} from "../../generated/bindings";
import {
  claudeCodeSettings,
  codexSettings,
  diagramRepairDefaults,
  inlineChatDefaults,
  saveClaudeCodeSettings,
  saveCodexSettings,
  saveDiagramRepairDefaults,
  saveInlineChatDefaults,
  updateAgentConfiguration,
} from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { promptRefinementSettings, updatePromptRefinementModel } from "../../ipc/prompts";
import { useAgentModels } from "../composer/AgentModels";
import { type ModelPair, discussionChoice, selectionWithDefault, updatedText } from "./agentChoice";
import { ModelDefaultRow } from "./ModelDefaultRow";
import { ProviderSection } from "./ProviderSection";
import { Searchable } from "./Searchable";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";
import { applyVisibility, defaultAfterHiding } from "./modelVisibility";

/** The providers in selector order. */
const providerKinds: readonly ProviderKind[] = ["Codex", "ClaudeCode"];

const providersInfo =
  "Every provider is optional. A provider that is off starts no program and offers no models; with none on, reading and discussions still work. Peer Spec uses the programs you installed and never asks for your credentials: sign in through the provider itself.";

const discussionInfo = {
  title: "About the discussion default",
  details:
    "The default model and reasoning for new discussions. Each discussion keeps its own model, reasoning and mode. Changes in a discussion never change these defaults.",
};

const refinerInfo = {
  title: "About the prompt refiner",
  details:
    "The prompt refiner improves a draft prompt using the instructions on the Prompts page. It uses this model and reasoning choice. Refiner instructions cannot be saved until a model is chosen.",
};

const diagramInfo = {
  title: "About diagram repair",
  details:
    "The Fix diagram button creates a diagram discussion and asks the agent to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal.",
};

/**
 * One provider's saved settings: read when the page opens and whenever another window saves the
 * Agent settings, and saved with `write`; a save then checks every provider again, because the
 * models and the state depend on which providers are on.
 */
function useProviderSettings<T>(
  read: () => Promise<T>,
  write: (next: T) => Promise<unknown>,
  check: () => void,
): [T | null, (next: T) => Promise<void>] {
  const [value, setValue] = useState<T | null>(null);
  const revision = useSettingsRevision("Agent");
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    read().then(
      (saved) => {
        if (current) setValue(saved);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
    // `read` is a module function; only a saved change reads again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [revision]);
  const save = useCallback(
    async (next: T): Promise<void> => {
      await write(next);
      setValue(next);
      check();
    },
    [write, check],
  );
  return [value, save];
}

/** What the Settings search matches the providers card by. */
export const providersSearchTerms = ["Providers", "Codex", "Claude Code", "Refresh models"] as const;

/**
 * The provider and model sections of the Agent page: each provider's state, program and models
 * (Codex and Claude Code, presented the same way, each optional), one Refresh models for the whole
 * app, the default models (discussions, prompt refiner, diagram repair) and, collapsed, which
 * models and levels the pickers show. Opening the page reads saved files only; the
 * models are the launch's discovery (SPEC-014 D12) until the person presses Refresh models, and the
 * page rendering never asks Codex. A model pair saves as soon as either pop-up changes.
 */
export function AgentSettings(): ReactElement {
  const models = useAgentModels();
  const { setup, configuration, configurationSaved, noteFailure } = models;
  const [discussion, setDiscussion] = useState<ModelPair | null | undefined>(undefined);
  const [refiner, setRefiner] = useState<ModelPair | null | undefined>(undefined);
  const [diagram, setDiagram] = useState<ModelPair | null | undefined>(undefined);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [codex, saveCodex] = useProviderSettings<CodexSettings>(
    codexSettings,
    saveCodexSettings,
    models.discover,
  );
  const [claude, saveClaude] = useProviderSettings<ClaudeCodeSettings>(
    claudeCodeSettings,
    saveClaudeCodeSettings,
    models.discover,
  );
  // Another window saved one of the model choices.
  const settingsRevision = useSettingsRevision(
    "InlineChatDefaults",
    "PromptRefinement",
    "DiagramRepairDefaults",
  );

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    Promise.all([inlineChatDefaults(), promptRefinementSettings(), diagramRepairDefaults()]).then(
      ([inline, refinement, repair]) => {
        if (!current) return;
        setDiscussion(inline);
        setRefiner(refinement.model);
        setDiagram(repair);
      },
      (error: unknown) => {
        if (current) setLoadFailure(`The saved models could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [settingsRevision]);

  const discussionPair = discussionChoice(discussion, configuration);

  const writeDiscussion = useCallback(
    async (pair: ModelPair): Promise<void> => {
      try {
        if (setup === null) throw new Error("Refresh models before choosing a default model.");
        const selection = await updateAgentConfiguration((saved, switches) =>
          selectionWithDefault(saved, switches, setup, pair),
        );
        // The selection is saved even when the discussion default below fails to save.
        configurationSaved(selection);
        await saveInlineChatDefaults(pair);
        setDiscussion(pair);
      } catch (error: unknown) {
        noteFailure(error);
        throw error;
      }
    },
    [setup, configurationSaved, noteFailure],
  );

  const writeRefiner = useCallback(async (pair: ModelPair): Promise<void> => {
    await updatePromptRefinementModel(pair);
    setRefiner(pair);
  }, []);

  const writeDiagram = useCallback(async (pair: ModelPair): Promise<void> => {
    await saveDiagramRepairDefaults(pair);
    setDiagram(pair);
  }, []);

  const available = setup?.available;
  const loaded = setup?.models ?? null;
  // The default pickers offer what the composers' pickers do.
  const shownModels = models.pickable?.models ?? null;

  // A default whose model or level was just hidden moves to the first shown choice (proposal 6.6).
  const moveHiddenDefaults = async (visibility: ModelVisibility): Promise<void> => {
    const { models: shown } = applyVisibility(loaded ?? [], visibility);
    const moves: Array<[ModelPair | null | undefined, (pair: ModelPair) => Promise<void>]> = [
      [discussionPair, writeDiscussion],
      [refiner, writeRefiner],
      [diagram, writeDiagram],
    ];
    for (const [saved, write] of moves) {
      const moved = saved === undefined || saved === null ? null : defaultAfterHiding(saved, shown);
      if (moved !== null) await write(moved);
    }
  };

  return (
    <>
      <Searchable terms={providersSearchTerms}>
        <div className="settings-heading">
          <h3>Providers</h3>
          <InfoButton title="About providers" details={providersInfo} />
          <span className="settings-spacer" />
          {models.discoveredAt !== null && (
            <span className="settings-caption">{updatedText(models.discoveredAt)}</span>
          )}
          {models.discovering ? <Button onClick={models.cancelDiscovery}>Cancel</Button> : null}
          <Button disabled={models.discovering} onClick={models.discover}>
            {models.discovering ? "Checking…" : "Refresh models"}
          </Button>
        </div>
        {models.refusal !== null && (
          <InlineNotice severity="warning" title="Agents cannot start turns on this computer yet">
            {models.refusal.message}
          </InlineNotice>
        )}
        {providerKinds.map((provider) => (
          <ProviderSection
            key={provider}
            provider={provider}
            settings={provider === "Codex" ? codex : claude}
            status={setup?.providers.find((status) => status.provider === provider)}
            checking={models.discovering}
            modelNames={(loaded ?? [])
              .filter((model) => model.provider === provider)
              .map((model) => model.display_name)}
            onSave={provider === "Codex" ? saveCodex : saveClaude}
            onCheck={models.discover}
          />
        ))}
        {models.failure !== null && models.failure !== setup?.diagnostic && (
          <InlineNotice>{models.failure}</InlineNotice>
        )}
        {codex?.enabled === false && claude?.enabled === false && (
          <InlineNotice severity="warning" title="No provider is on">
            Reading and discussions work, but no agent can answer or propose changes. Turn on Codex or Claude
            Code above.
          </InlineNotice>
        )}
      </Searchable>
      <hr className="settings-rule" />
      <div className="settings-heading">
        <h3>Models</h3>
      </div>
      {loaded === null && <p className="settings-caption">Refresh models to choose a model.</p>}
      {loaded !== null && loaded.length === 0 && available === true && (
        <p className="settings-caption">No models loaded. Refresh models to try again.</p>
      )}
      <div className="settings-model-defaults" role="table" aria-label="Default models">
        <ModelDefaultRow
          label="Discussions"
          description="Default for new discussions."
          info={discussionInfo}
          saved={discussionPair}
          models={shownModels}
          discovering={models.discovering}
          write={writeDiscussion}
        />
        <ModelDefaultRow
          label="Prompt refiner"
          description="Rewrites a request before it is sent."
          info={refinerInfo}
          saved={refiner}
          models={shownModels}
          discovering={models.discovering}
          write={writeRefiner}
          copyFrom={discussionPair ?? null}
        />
        <ModelDefaultRow
          label="Diagram repair"
          description="Fixes diagrams that fail to render."
          info={diagramInfo}
          saved={diagram}
          models={shownModels}
          discovering={models.discovering}
          write={writeDiagram}
          copyFrom={discussionPair ?? null}
        />
      </div>
      <ModelVisibilitySettings models={loaded} visibility={models.visibility} onSaved={moveHiddenDefaults} />
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </>
  );
}
