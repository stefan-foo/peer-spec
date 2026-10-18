import { type ReactElement, useCallback, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice } from "../../components";
import type { ModelDefault, ProviderKind } from "../../generated/bindings";
import {
  claudeCodeSettings,
  codexSettings,
  configureAgent,
  diagramRepairDefaults,
  inlineChatDefaults,
  saveClaudeCodeSettings,
  saveDiagramRepairDefaults,
  saveInlineChatDefaults,
  updateCodexSettings,
} from "../../ipc/agentSettings";
import { agentConfiguration } from "../../ipc/composer";
import { describeFailure, hasHost } from "../../ipc/host";
import { promptRefinementSettings, updatePromptRefinementModel } from "../../ipc/prompts";
import { useAgentModels } from "../composer/AgentModels";
import { type ModelPair, updatedText } from "./agentChoice";
import { AgentLimitsSettings } from "./AgentLimitsSettings";
import { ModelDefaultRow } from "./ModelDefaultRow";
import { ProviderSection, type ProviderSettingsValue } from "./ProviderSection";
import { Searchable } from "./Searchable";
import { SettingsSection } from "./SettingsSection";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";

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
    "The prompt refiner improves a draft prompt using the instructions on the Prompts page. Same as Discussions follows the app's Discussions model and reasoning for each new refinement.",
};

const diagramInfo = {
  title: "About diagram repair",
  details:
    "The Fix diagram button creates a diagram discussion and asks the agent to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal.",
};

/**
 * One provider's saved program settings (turned on, executable): read when the page opens and
 * whenever another window saves the Agent settings, and saved with `write`, which resolves with
 * what it saved; a save then checks every provider again, because the models and the state depend
 * on which providers are on.
 */
function useProviderSettings(
  read: () => Promise<ProviderSettingsValue>,
  write: (next: ProviderSettingsValue) => Promise<ProviderSettingsValue>,
  check: () => void,
): [ProviderSettingsValue | null, (next: ProviderSettingsValue) => Promise<void>] {
  const [value, setValue] = useState<ProviderSettingsValue | null>(null);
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
    async (next: ProviderSettingsValue): Promise<void> => {
      setValue(await write(next));
      check();
    },
    [write, check],
  );
  return [value, save];
}

/** Saves Codex's program settings, keeping its integration switches. */
function writeCodex(next: ProviderSettingsValue): Promise<ProviderSettingsValue> {
  return updateCodexSettings((saved) => ({
    ...saved,
    enabled: next.enabled,
    executable_path: next.executable_path,
  }));
}

/** Saves Claude Code's program settings, which are its whole section. */
async function writeClaude(next: ProviderSettingsValue): Promise<ProviderSettingsValue> {
  await saveClaudeCodeSettings(next);
  return next;
}

/** What the Settings search matches the providers card by. */
export const providersSearchTerms = ["Providers", "Codex", "Claude Code", "Refresh models"] as const;

/** What the Settings search matches the default models table and the models table by. */
const defaultModelsSearchTerms = [
  "Default models",
  "Discussions",
  "Prompt refiner",
  "Diagram repair",
] as const;
const modelsSearchTerms = ["Models", "Reasoning", "Pickers"] as const;

/**
 * The provider and model sections of the Agent page: each provider's state, program and models
 * (Codex and Claude Code, presented the same way, each optional), one Refresh models for the whole
 * app, the default models table (discussions, prompt refiner, diagram repair) and the models table
 * of which models and levels the pickers show. Opening the page reads saved files only; the
 * models are the launch's discovery (SPEC-014 D12) until the person presses Refresh models, and the
 * page rendering never asks Codex for models. A model pair saves as soon as either pop-up changes.
 * The usage limits section between the providers and the default models is the one part that reads
 * from a provider when the page opens (the account limits, once; `AgentLimitsSettings`).
 */
export function AgentSettings(): ReactElement {
  const models = useAgentModels();
  const { setup, configurationSaved, noteFailure } = models;
  const [discussion, setDiscussion] = useState<ModelPair | null | undefined>(undefined);
  const [refiner, setRefiner] = useState<ModelDefault | undefined>(undefined);
  const [diagram, setDiagram] = useState<ModelDefault | undefined>(undefined);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [codex, saveCodex] = useProviderSettings(codexSettings, writeCodex, models.discover);
  const [claude, saveClaude] = useProviderSettings(claudeCodeSettings, writeClaude, models.discover);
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

  const discussionPair = discussion;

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
    const preference: ModelDefault =
      pair === null ? { kind: "inherit" } : { kind: "explicit", selection: pair };
    await updatePromptRefinementModel(preference);
    setRefiner(preference);
  }, []);

  const writeDiagram = useCallback(async (pair: ModelPair | null): Promise<void> => {
    const preference: ModelDefault =
      pair === null ? { kind: "inherit" } : { kind: "explicit", selection: pair };
    await saveDiagramRepairDefaults(preference);
    setDiagram(preference);
  }, []);

  const available = setup?.available;
  const loaded = setup?.models ?? null;
  // The default pickers offer what the composers' pickers do.
  const shownModels = models.pickable?.models ?? null;

  const visibilitySaved = async (): Promise<void> => {
    const [inline, refinement, repair] = await Promise.all([
      inlineChatDefaults(),
      promptRefinementSettings(),
      diagramRepairDefaults(),
      models.refreshPickable(),
    ]);
    setDiscussion(inline);
    setRefiner(refinement.model);
    setDiagram(repair);
  };

  const explicitPair = (preference: ModelDefault | undefined): ModelPair | null | undefined =>
    preference === undefined ? undefined : preference.kind === "inherit" ? null : preference.selection;

  return (
    <>
      <Searchable terms={providersSearchTerms}>
        <SettingsSection
          title="Providers"
          description="The programs that run the agent. Each one is optional."
          info={{ title: "About providers", details: providersInfo }}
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
              Reading and discussions work, but no agent can answer or propose changes. Turn on Codex or
              Claude Code above.
            </InlineNotice>
          )}
        </SettingsSection>
      </Searchable>
      <AgentLimitsSettings />
      <Searchable terms={defaultModelsSearchTerms}>
        <SettingsSection
          title="Default models"
          description="The model and reasoning that new discussions and helpers use."
        >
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
              saved={discussionPair}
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
              saved={explicitPair(refiner)}
              models={shownModels}
              discovering={models.discovering}
              write={writeRefiner}
              inherit
            />
            <ModelDefaultRow
              label="Diagram repair"
              info={diagramInfo}
              saved={explicitPair(diagram)}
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
        <ModelVisibilitySettings picker={models.pickable} onSaved={visibilitySaved} />
      </Searchable>
    </>
  );
}
