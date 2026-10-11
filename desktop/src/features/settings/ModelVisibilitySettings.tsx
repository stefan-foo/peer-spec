import { type ReactElement, useEffect, useState } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { ModelPickerState, ModelRef } from "../../generated/bindings";
import { toggleModelVisibility } from "../../ipc/agentSettings";
import { agentModelKey, capitalized } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { RowStatusView } from "./SettingsRow";

interface VisibilityEdit {
  model: ModelRef;
  effort: string | null;
  shown: boolean;
}

/** Core-owned Advanced rows; saving refreshes the shared picker snapshot. */
export interface ModelVisibilitySettingsProps {
  picker: ModelPickerState | null;
  onSaved: () => Promise<void>;
}

/** Presents the provider's model table. Eligibility and resulting choices come from the core. */
export function ModelVisibilitySettings({ picker, onSaved }: ModelVisibilitySettingsProps): ReactElement {
  const [open, setOpen] = useState(false);
  const choice = useSavedChoice<VisibilityEdit>(async (edit) => {
    await toggleModelVisibility(edit.model, edit.effort, edit.shown);
    await onSaved();
  });
  const { load } = choice;
  useEffect(() => {
    const first = picker?.rows[0];
    if (first !== undefined)
      load({
        model: { provider: first.model.provider, model_id: first.model.id },
        effort: null,
        shown: first.shown,
      });
  }, [picker, load]);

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
          {picker === null || picker.rows.length === 0 ? (
            <p className="settings-caption">Refresh models to choose which are shown.</p>
          ) : (
            <>
              {picker.unavailable && (
                <InlineNotice severity="warning">
                  None of the shown models is available. Show an available model or refresh models.
                </InlineNotice>
              )}
              <RowStatusView status={choice.status} />
              <table className="settings-model-visibility" aria-label="Models shown in pickers">
                <tbody>
                  {picker.rows.map((row) => {
                    const ref = { provider: row.model.provider, model_id: row.model.id };
                    return (
                      <tr
                        key={agentModelKey(row.model)}
                        className={row.shown ? undefined : "settings-model-hidden"}
                      >
                        <th scope="row">
                          <label className="settings-check">
                            <input
                              type="checkbox"
                              checked={row.shown}
                              disabled={choice.busy || !row.can_toggle}
                              onChange={(event) => {
                                choice.choose({ model: ref, effort: null, shown: event.target.checked });
                              }}
                            />
                            {row.model.display_name}
                          </label>
                        </th>
                        <td>
                          <div
                            className="settings-reasoning-toggles"
                            role="group"
                            aria-label={`${row.model.display_name} reasoning levels`}
                          >
                            {row.reasoning.map((level) => (
                              <button
                                key={level.effort}
                                type="button"
                                aria-pressed={level.shown}
                                disabled={choice.busy || !level.can_toggle}
                                onClick={() => {
                                  choice.choose({ model: ref, effort: level.effort, shown: !level.shown });
                                }}
                              >
                                {capitalized(level.effort)}
                              </button>
                            ))}
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              {choice.status.kind === "failed" && (
                <div className="settings-row-notice">
                  <InlineNotice>{choice.status.message}</InlineNotice>
                  <Button onClick={choice.retry}>Retry</Button>
                </div>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
}
