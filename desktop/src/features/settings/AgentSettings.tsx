import { type ReactElement, useCallback, useEffect, useState } from "react";

import { useSettingsChanged } from "../../app/useSettingsChanged";
import { Button, InfoButton, InlineNotice } from "../../components";
import {
  diagramRepairDefaults,
  inlineChatDefaults,
  saveDiagramRepairDefaults,
  saveInlineChatDefaults,
  updateAgentConfiguration,
} from "../../ipc/agentSettings";
import { describeFailure, hasHost } from "../../ipc/host";
import { promptRefinementSettings, updatePromptRefinementModel } from "../../ipc/prompts";
import { useAgentModels } from "../composer/AgentModels";
import { type ModelPair, discussionChoice, selectionWithDefault, updatedText } from "./agentChoice";
import { ModelDefaultRow } from "./ModelDefaultRow";
import { SettingsPage } from "./SettingsPage";

const executableInfo =
  "Peer Spec starts Codex without a shell and uses the first of these that starts as a native program: the saved path, the Codex install directory variable, the operating system's official installer locations, the PATH, then known package layouts. Launcher scripts are never run.";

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
    "The Fix diagram button creates a diagram discussion and asks Codex to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal.",
};

/** What the person reads in the provider row: the state of Codex as the last discovery found it. */
function providerState(discovering: boolean, available: boolean | undefined): string {
  if (discovering) return "Checking…";
  if (available === undefined) return "Not checked";
  return available ? "Ready" : "Unavailable";
}

/**
 * The Agent page: Codex's state and executable, one Refresh models for the whole app, and the
 * default models (discussions, prompt refiner, diagram repair). Opening the page reads saved files only; Codex is
 * asked for its models when the person presses Refresh models, never because the page rendered
 * (REQ-057.5). A model pair saves as soon as either pop-up changes.
 */
export function AgentSettings(): ReactElement {
  const models = useAgentModels();
  const { setup, configuration, configurationSaved, noteFailure } = models;
  const [discussion, setDiscussion] = useState<ModelPair | null | undefined>(undefined);
  const [refiner, setRefiner] = useState<ModelPair | null | undefined>(undefined);
  const [diagram, setDiagram] = useState<ModelPair | null | undefined>(undefined);
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [reads, setReads] = useState(0);
  // Another window saved one of the model choices.
  const reread = useCallback(() => {
    setReads((count) => count + 1);
  }, []);
  useSettingsChanged("InlineChatDefaults", reread);
  useSettingsChanged("PromptRefinement", reread);
  useSettingsChanged("DiagramRepairDefaults", reread);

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
  }, [reads]);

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

  return (
    <SettingsPage title="Agent">
      <div className="settings-heading">
        <h3>Provider</h3>
        <InfoButton title="About the Codex executable" details={executableInfo} />
      </div>
      <div className="agent-provider">
        <div className="agent-provider-line">
          <span className="agent-provider-name">Codex</span>
          <span className="agent-provider-state" data-state={available === false ? "unavailable" : undefined}>
            {providerState(models.discovering, available)}
          </span>
          <span className="settings-spacer" />
          {models.discoveredAt !== null && (
            <span className="settings-caption">{updatedText(models.discoveredAt)}</span>
          )}
          {models.discovering ? <Button onClick={models.cancelDiscovery}>Cancel</Button> : null}
          <Button disabled={models.discovering} onClick={models.discover}>
            {models.discovering ? "Loading models…" : "Refresh models"}
          </Button>
        </div>
        {setup !== null && (
          <span className="agent-provider-path" title={setup.executable_path}>
            {setup.executable_path === "" ? "No executable found" : setup.executable_path}
          </span>
        )}
      </div>
      {models.refusal !== null && (
        <InlineNotice severity="warning" title="Agents cannot start turns on this computer yet">
          {models.refusal.message}
        </InlineNotice>
      )}
      {setup?.available === false && (
        <InlineNotice severity="warning" title="Codex is unavailable">
          {setup.diagnostic ?? "Codex could not be started."}
        </InlineNotice>
      )}
      {models.failure !== null && models.failure !== setup?.diagnostic && (
        <InlineNotice>{models.failure}</InlineNotice>
      )}
      <hr className="settings-rule" />
      <div className="settings-heading">
        <h3>Models</h3>
      </div>
      {loaded === null && <p className="settings-caption">Refresh models to choose a model.</p>}
      {loaded !== null && loaded.length === 0 && available === true && (
        <p className="settings-caption">No models loaded. Refresh models to try again.</p>
      )}
      <ModelDefaultRow
        label="Discussions"
        info={discussionInfo}
        saved={discussionPair}
        models={loaded}
        discovering={models.discovering}
        write={writeDiscussion}
      />
      <ModelDefaultRow
        label="Prompt refiner"
        info={refinerInfo}
        saved={refiner}
        models={loaded}
        discovering={models.discovering}
        write={writeRefiner}
        copyFrom={discussionPair ?? null}
      />
      <ModelDefaultRow
        label="Diagram repair"
        info={diagramInfo}
        saved={diagram}
        models={loaded}
        discovering={models.discovering}
        write={writeDiagram}
        copyFrom={discussionPair ?? null}
      />
      <p className="settings-caption">The Single worker model is set on the Agent edits page.</p>
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </SettingsPage>
  );
}
