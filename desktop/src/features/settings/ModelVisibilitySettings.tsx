import { type ReactElement, useEffect, useState } from "react";

import { Icon, InlineNotice } from "../../components";
import type { AgentModel, ModelVisibility } from "../../generated/bindings";
import { saveModelVisibility } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { agentModelKey, capitalized } from "./agentChoice";
import {
  type VisibilityView,
  canToggleVisibility,
  toggledVisibility,
  visibilityView,
} from "./modelVisibility";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** Props of {@link ModelVisibilitySettings}. */
export interface ModelVisibilitySettingsProps {
  /** The models of the last discovery; `null` before any. */
  models: readonly AgentModel[] | null;
  /** The saved visibility; `undefined` while it is read. */
  visibility: ModelVisibility | undefined;
  /**
   * Runs after a visibility was saved, with it, so the defaults that became hidden can move to the
   * first shown choice. A rejection is shown under the table.
   */
  onSaved: (visibility: ModelVisibility) => Promise<void>;
}

/**
 * Agent > Advanced, collapsed until opened (REQ-094.4, D12): which models and reasoning levels the
 * pickers offer. Every checkbox saves at once. The last shown model and the last shown level are
 * disabled, because the core keeps at least one of each; showing everything is saved as "all" so
 * models discovered later appear. A saved choice that matches nothing discovered is shown as every
 * choice shown, with a notice.
 */
export function ModelVisibilitySettings({
  models,
  visibility,
  onSaved,
}: ModelVisibilitySettingsProps): ReactElement {
  const [open, setOpen] = useState(false);
  const [movedFailure, setMovedFailure] = useState<string | null>(null);
  const choice = useSavedChoice<ModelVisibility>(async (next) => {
    setMovedFailure(null);
    await saveModelVisibility(next);
    try {
      await onSaved(next);
    } catch (error: unknown) {
      setMovedFailure(`A default model could not move to a shown choice: ${describeFailure(error)}`);
    }
  });
  const { load } = choice;
  useEffect(() => {
    if (visibility !== undefined) load(visibility);
  }, [visibility, load]);

  const discovered = models ?? [];
  const view: VisibilityView | null = choice.value === null ? null : visibilityView(discovered, choice.value);
  const change = (edit: Parameters<typeof toggledVisibility>[2]): void => {
    if (view !== null) choice.choose(toggledVisibility(discovered, view, edit));
  };

  return (
    <div className="settings-advanced">
      <button
        type="button"
        className="settings-disclosure"
        aria-expanded={open}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
      >
        <Icon name={open ? "disclosureExpanded" : "disclosure"} size={12} />
        Advanced: models and reasoning levels in pickers
      </button>
      {open && (
        <div className="settings-advanced-body">
          {view === null || discovered.length === 0 ? (
            <p className="settings-caption">Refresh models to choose which are shown.</p>
          ) : (
            <>
              {view.fallback && (
                <InlineNotice severity="warning">
                  None of the models you chose is available, so pickers show every model.
                </InlineNotice>
              )}
              <SettingsRow label="Models" status={choice.status} onRetry={choice.retry}>
                <div className="settings-checks" role="group" aria-label="Models shown in pickers">
                  {discovered.map((model) => {
                    const key = agentModelKey(model);
                    const shown = view.shownModels.has(key);
                    const canChange = canToggleVisibility(discovered, view, { model: key, shown: !shown });
                    return (
                      <label key={key} className="settings-check">
                        <input
                          type="checkbox"
                          checked={shown}
                          disabled={choice.busy || !canChange}
                          title={
                            !canChange
                              ? "At least one model and a supported reasoning level must stay shown"
                              : undefined
                          }
                          onChange={(event) => {
                            change({ model: key, shown: event.target.checked });
                          }}
                        />
                        {model.display_name}
                      </label>
                    );
                  })}
                </div>
              </SettingsRow>
              <SettingsRow label="Reasoning levels">
                <div className="settings-checks" role="group" aria-label="Reasoning levels shown in pickers">
                  {view.efforts.map((effort) => {
                    const shown = view.shownEfforts.has(effort);
                    const canChange = canToggleVisibility(discovered, view, { effort, shown: !shown });
                    return (
                      <label key={effort} className="settings-check">
                        <input
                          type="checkbox"
                          checked={shown}
                          disabled={choice.busy || !canChange}
                          title={
                            !canChange
                              ? "At least one reasoning level must stay shown for every shown model"
                              : undefined
                          }
                          onChange={(event) => {
                            change({ effort, shown: event.target.checked });
                          }}
                        />
                        {capitalized(effort)}
                      </label>
                    );
                  })}
                </div>
              </SettingsRow>
            </>
          )}
          {movedFailure !== null && <InlineNotice>{movedFailure}</InlineNotice>}
        </div>
      )}
    </div>
  );
}
