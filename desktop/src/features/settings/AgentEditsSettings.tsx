import { type ReactElement, useCallback, useEffect, useState } from "react";

import { Button, InlineNotice, PopUpButton, Switch } from "../../components";
import type { ConflictPolicy } from "../../generated/bindings";
import {
  agentEditPreferences,
  editingOptions,
  saveAgentEditPreferences,
  updateEditingOptions,
} from "../../ipc/editing";
import { describeFailure, hasHost } from "../../ipc/host";
import { useAgentModels } from "../composer/AgentModels";
import {
  conflictChoices,
  idleChoices,
  idleMinutes,
  idleValue,
  sameAsDiscussions,
  selectionForModel,
  type WorkerSelection,
  withWorker,
  workerModelChoices,
  workerReasoningChoices,
  workerSelectionOf,
} from "./agentEdits";
import { agentModelKey, modelKey } from "./agentChoice";
import { type RowStatus, useSavedChoice } from "./savedChoice";
import { SettingsPage } from "./SettingsPage";
import { SettingsRow } from "./SettingsRow";

/** The status of a row whose value was not the last one changed. */
const quietStatus: RowStatus = { kind: "idle" };

const approvalInfo = {
  title: "About automatic agent edits",
  details:
    "Agent requests apply completed edits to existing specification files without an Accept step. This switch saves immediately as the default for new requests. Each session can choose its own approval beside the model selector. Ask stays read-only. Changed target files require review unless the request separately opted into clean merging or bounded reconciliation; source history and recovery evidence are retained.",
};

const conflictInfo = {
  title: "About conflict handling",
  details:
    "Applies to future requests. Clean merging preserves unambiguous independent line changes. Reconciliation permits one additional model turn for overlap and requires a compatibility decision. Automatic source application still requires each request's separate Auto-approve selection. A clean text merge does not prove that requirements agree.",
};

const contextInfo = {
  title: "About worker context",
  details:
    "Compatible worker jobs may reuse a specification-owned provider session with fresh source and verified receipts. Chat history stays separate. Fresh context retains source history and job attribution. Queued requests keep their submitted choices.",
};

const workerModelInfo = {
  title: "About the worker model",
  details:
    "The single worker uses this model and reasoning effort instead of the defaults for discussions. Models are loaded from Codex only when you ask, so opening this page starts no agent.",
};

/**
 * The Agent edits page: how agent edits are approved and how specifications run them by default.
 * Every control is a choice that saves when it changes. The approval default is its own file; every
 * other control is one field of the core's `EditingOptions`, which the core replaces as a whole, so
 * each change reads the saved options, changes its field and saves the result (re-read at each
 * change, and when the page opens). The Single worker defaults are always shown: they apply to any
 * specification that runs in Single worker mode, whether or not one is open. The choice of a
 * specification's own agent mode waits for the specification's activity (T3.4).
 */
export function AgentEditsSettings(): ReactElement {
  const models = useAgentModels();
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const [reloads, setReloads] = useState(0);
  // The model and its reasoning are one saved choice; its status shows under the row last changed.
  const [changedRow, setChangedRow] = useState<"model" | "reasoning">("model");

  const approval = useSavedChoice<boolean>(async (automaticallyApply) => {
    await saveAgentEditPreferences({ automatically_apply: automaticallyApply });
  });
  const conflict = useSavedChoice<ConflictPolicy>(async (policy) => {
    await updateEditingOptions((saved) => ({ ...saved, conflict_policy: policy }));
  });
  const freshContext = useSavedChoice<boolean>(async (fresh) => {
    await updateEditingOptions((saved) => ({ ...saved, fresh_context: fresh }));
  });
  // The pop-up value of the inactivity choice ("0" is disabled).
  const idle = useSavedChoice<string>(async (value) => {
    await updateEditingOptions((saved) => ({ ...saved, idle_context_minutes: idleMinutes(value) }));
  });
  const worker = useSavedChoice<WorkerSelection>(async (selection) => {
    await updateEditingOptions((saved) => withWorker(saved, selection));
  });
  const loadApproval = approval.load;
  const loadConflict = conflict.load;
  const loadFreshContext = freshContext.load;
  const loadIdle = idle.load;
  const loadWorker = worker.load;

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    Promise.all([agentEditPreferences(), editingOptions()])
      .then(([preferences, options]) => {
        if (!current) return;
        loadApproval(preferences.automatically_apply);
        loadConflict(options.conflict_policy);
        loadFreshContext(options.fresh_context);
        loadIdle(idleValue(options.idle_context_minutes));
        loadWorker(workerSelectionOf(options));
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [reloads, loadApproval, loadConflict, loadFreshContext, loadIdle, loadWorker]);

  const reload = useCallback((): void => {
    setLoadFailure(null);
    setReloads((count) => count + 1);
  }, []);

  const available = models.setup?.models ?? null;
  const savedModel = worker.value?.model ?? null;
  const savedReasoning = worker.value?.reasoning ?? null;
  const selectedModel =
    savedModel === null
      ? null
      : (available?.find((model) => agentModelKey(model) === modelKey(savedModel)) ?? null);

  const chooseWorkerModel = (key: string): void => {
    if (savedModel !== null && key === modelKey(savedModel)) return;
    setChangedRow("model");
    if (key === sameAsDiscussions) {
      worker.choose(selectionForModel(null));
      return;
    }
    const chosen = available?.find((model) => agentModelKey(model) === key);
    if (chosen !== undefined) worker.choose(selectionForModel(chosen));
  };

  return (
    <SettingsPage title="Agent edits">
      <div className="settings-heading">
        <h3>This specification</h3>
      </div>
      <p className="settings-body settings-secondary">Select a specification to choose its agent mode.</p>
      <hr className="settings-rule" />

      <div className="settings-heading">
        <h3>Defaults</h3>
      </div>
      {loadFailure !== null && (
        <div className="settings-row-notice">
          <InlineNotice>{loadFailure}</InlineNotice>
          <Button onClick={reload}>Retry</Button>
        </div>
      )}
      {approval.value !== null && (
        <SettingsRow
          label="Auto-approve agent changes"
          info={approvalInfo}
          status={approval.status}
          onRetry={approval.retry}
        >
          <Switch
            label="Auto-approve agent changes"
            checked={approval.value}
            disabled={approval.busy}
            onChange={approval.choose}
          />
        </SettingsRow>
      )}
      {conflict.value !== null && (
        <SettingsRow
          label="Conflict handling"
          info={conflictInfo}
          status={conflict.status}
          onRetry={conflict.retry}
        >
          <PopUpButton<ConflictPolicy>
            label="Conflict handling"
            options={conflictChoices}
            value={conflict.value}
            disabled={conflict.busy}
            onChange={conflict.choose}
          />
        </SettingsRow>
      )}
      <hr className="settings-rule" />

      <div className="settings-heading">
        <h3>Single worker defaults</h3>
      </div>
      <p className="settings-caption">Used when a specification runs in Single worker mode.</p>
      {freshContext.value !== null && (
        <SettingsRow
          label="Worker context"
          info={contextInfo}
          status={freshContext.status}
          onRetry={freshContext.retry}
        >
          <PopUpButton<"reuse" | "fresh">
            label="Worker context"
            options={[
              { value: "reuse", label: "Automatic reuse" },
              { value: "fresh", label: "Fresh for each job" },
            ]}
            value={freshContext.value ? "fresh" : "reuse"}
            disabled={freshContext.busy}
            onChange={(value) => {
              freshContext.choose(value === "fresh");
            }}
          />
        </SettingsRow>
      )}
      {freshContext.value === false && idle.value !== null && (
        <SettingsRow label="Fresh context after inactivity" status={idle.status} onRetry={idle.retry}>
          <PopUpButton<string>
            label="Fresh context after inactivity"
            options={idleChoices(idleMinutes(idle.value))}
            value={idle.value}
            disabled={idle.busy}
            onChange={idle.choose}
          />
        </SettingsRow>
      )}
      {worker.value !== null && (
        <>
          <SettingsRow
            label="Worker model"
            info={workerModelInfo}
            status={changedRow === "model" ? worker.status : quietStatus}
            onRetry={worker.retry}
          >
            <PopUpButton<string>
              label="Worker model"
              options={workerModelChoices(savedModel, available)}
              value={savedModel === null ? sameAsDiscussions : modelKey(savedModel)}
              disabled={worker.busy}
              onChange={chooseWorkerModel}
            />
          </SettingsRow>
          {models.setup === null && (
            <div className="settings-actions">
              <Button size="small" disabled={models.discovering} onClick={models.discover}>
                {models.discovering ? "Loading models…" : "Load models"}
              </Button>
              <span className="settings-caption">Models load from Codex when you ask.</span>
            </div>
          )}
          {models.failure !== null && <InlineNotice>{models.failure}</InlineNotice>}
          {savedModel !== null && savedReasoning !== null && (
            <SettingsRow
              label="Worker reasoning"
              status={changedRow === "reasoning" ? worker.status : quietStatus}
              onRetry={worker.retry}
            >
              <PopUpButton<string>
                label="Worker reasoning"
                options={workerReasoningChoices(selectedModel?.reasoning_efforts ?? null, savedReasoning)}
                value={savedReasoning}
                disabled={worker.busy}
                onChange={(effort) => {
                  setChangedRow("reasoning");
                  worker.choose({ model: savedModel, reasoning: effort });
                }}
              />
            </SettingsRow>
          )}
        </>
      )}
    </SettingsPage>
  );
}
