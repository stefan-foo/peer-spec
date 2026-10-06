import { type KeyboardEvent, type ReactElement, useEffect, useId, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, PopUpButton, useReturnFocusOnClose } from "../../components";
import type { ConflictPolicy, EditingOptions } from "../../generated/bindings";
import { useAgentModels } from "../composer/AgentModels";
import { agentModelKey, modelKey } from "../settings/agentChoice";
import {
  conflictChoices,
  conflictInfo,
  contextInfo,
  idleChoices,
  idleMinutes,
  idleValue,
  sameAsDiscussions,
  selectionForModel,
  withWorker,
  workerModelChoices,
  workerModelInfo,
  workerReasoningChoices,
} from "../settings/agentEdits";
import { SettingsRow } from "../settings/SettingsRow";
import type { EditingState } from "./useEditing";

import "../settings/settings.css";

/**
 * Activity settings (`agent.md` §3): the options this specification's future requests use, kept as
 * a draft until Save, so Cancel discards every change. "Use app default" saves no override and
 * closes. The conflict handling applies in every mode; the worker rows apply when the selected
 * mode is Single worker. The core validates the options and keeps queued requests on the choices
 * they were submitted with. Models load from Codex only when asked.
 */
export function ActivityOptions({
  editing,
  onClose,
}: {
  editing: EditingState;
  onClose: () => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  const models = useAgentModels();
  const titleId = useId();
  const panel = useRef<HTMLDivElement>(null);
  const returnFocus = useReturnFocusOnClose();
  const saved = activity?.options ?? null;
  const [draft, setDraft] = useState<EditingOptions | null>(saved);
  // The draft follows the saved options while it has not been changed; a change in progress stays.
  const savedKey = saved === null ? null : JSON.stringify(saved);
  const [seen, setSeen] = useState(savedKey);
  if (savedKey !== seen) {
    if (saved !== null && (seen === null || JSON.stringify(draft) === seen)) setDraft(saved);
    setSeen(savedKey);
  }

  useEffect(() => {
    panel.current?.querySelector<HTMLElement>("select")?.focus();
  }, []);

  if (activity === null || draft === null) return null;

  const close = (): void => {
    returnFocus();
    onClose();
  };
  const available = models.setup?.models ?? null;
  const workerModel = draft.worker_model;
  const workerReasoning = draft.worker_reasoning;
  const selectedModel =
    workerModel === null
      ? null
      : (available?.find((model) => agentModelKey(model) === modelKey(workerModel)) ?? null);
  const singleWorker = activity.selected_mode === "SingleWorker";

  const save = (): void => {
    void actions?.saveOptions(draft).then((took) => {
      if (took) close();
    });
  };
  const useAppDefault = (): void => {
    void actions?.saveOptions(null).then((took) => {
      if (took) close();
    });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>): void => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    close();
  };

  return (
    <div
      ref={panel}
      className="activity-options"
      role="dialog"
      aria-labelledby={titleId}
      onKeyDown={onKeyDown}
    >
      <div className="activity-options-header">
        <h3 id={titleId} className="activity-options-title">
          Activity settings
        </h3>
        <IconButton
          variant="borderless"
          size="small"
          label="Close settings"
          icon={<Icon name="close" size={14} />}
          onClick={close}
        />
      </div>
      <div className="activity-options-source">
        <span className="activity-caption">
          {activity.uses_app_default ? "Using app default" : "Settings for this specification"}
        </span>
        {!activity.uses_app_default && (
          <Button size="small" variant="borderless" disabled={busy} onClick={useAppDefault}>
            Use app default
          </Button>
        )}
      </div>
      <SettingsRow label="Conflict handling" info={conflictInfo}>
        <PopUpButton<ConflictPolicy>
          label="Conflict handling"
          options={conflictChoices}
          value={draft.conflict_policy}
          disabled={busy}
          onChange={(policy) => {
            setDraft({ ...draft, conflict_policy: policy });
          }}
        />
      </SettingsRow>
      {singleWorker && (
        <>
          <hr className="activity-rule" />
          <SettingsRow label="Worker context" info={contextInfo}>
            <PopUpButton<"reuse" | "fresh">
              label="Worker context"
              options={[
                { value: "reuse", label: "Automatic reuse" },
                { value: "fresh", label: "Fresh for each job" },
              ]}
              value={draft.fresh_context ? "fresh" : "reuse"}
              disabled={busy}
              onChange={(value) => {
                setDraft({ ...draft, fresh_context: value === "fresh" });
              }}
            />
          </SettingsRow>
          {!draft.fresh_context && (
            <SettingsRow label="Fresh context after inactivity">
              <PopUpButton<string>
                label="Fresh context after inactivity"
                options={idleChoices(draft.idle_context_minutes ?? null)}
                value={idleValue(draft.idle_context_minutes)}
                disabled={busy}
                onChange={(value) => {
                  setDraft({ ...draft, idle_context_minutes: idleMinutes(value) });
                }}
              />
            </SettingsRow>
          )}
          <SettingsRow label="Worker model" info={workerModelInfo}>
            <PopUpButton<string>
              label="Worker model"
              options={workerModelChoices(workerModel, available)}
              value={workerModel === null ? sameAsDiscussions : modelKey(workerModel)}
              disabled={busy}
              onChange={(key) => {
                if (key === sameAsDiscussions) {
                  setDraft(withWorker(draft, selectionForModel(null)));
                  return;
                }
                const chosen = available?.find((model) => agentModelKey(model) === key);
                if (chosen !== undefined) setDraft(withWorker(draft, selectionForModel(chosen)));
              }}
            />
          </SettingsRow>
          {available === null && (
            <div className="settings-actions">
              <Button size="small" disabled={models.discovering} onClick={models.discover}>
                {models.discovering ? "Loading models…" : "Load models"}
              </Button>
              <span className="settings-caption">Models load from Codex when you ask.</span>
            </div>
          )}
          {models.failure !== null && <InlineNotice>{models.failure}</InlineNotice>}
          {workerModel !== null && workerReasoning !== null && (
            <SettingsRow label="Worker reasoning">
              <PopUpButton<string>
                label="Worker reasoning"
                options={workerReasoningChoices(selectedModel?.reasoning_efforts ?? null, workerReasoning)}
                value={workerReasoning}
                disabled={busy}
                onChange={(effort) => {
                  setDraft(withWorker(draft, { model: workerModel, reasoning: effort }));
                }}
              />
            </SettingsRow>
          )}
        </>
      )}
      <hr className="activity-rule" />
      <div className="activity-options-footer">
        {busy && <span className="settings-spinner" role="status" aria-label="Saving" />}
        <span className="activity-pane-spacer" />
        <Button disabled={busy} onClick={close}>
          Cancel
        </Button>
        <Button variant="prominent" disabled={busy} onClick={save}>
          Save
        </Button>
      </div>
    </div>
  );
}
