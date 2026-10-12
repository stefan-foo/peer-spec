import { type ReactElement, type ReactNode, useEffect, useRef, useState } from "react";

import { Button, Icon, InlineNotice, useTooltip } from "../../components";
import type { ModelPickerState, ModelRef } from "../../generated/bindings";
import { toggleModelVisibility } from "../../ipc/agentSettings";
import { agentModelKey, reasoningLabel } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { RowStatusView } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

interface VisibilityEdit {
  model: ModelRef;
  effort: string | null;
  shown: boolean;
}

/** Core-owned picker rows; saving refreshes the shared picker snapshot. */
export interface ModelVisibilitySettingsProps {
  picker: ModelPickerState | null;
  onSaved: () => Promise<void>;
}

/**
 * A show/hide toggle the core may refuse (hiding the last model, or a model's last level). A refused
 * toggle stays focusable and keeps its place, drawn disabled, and says why in its tooltip;
 * `aria-disabled` rather than `disabled` keeps the tooltip reachable by pointer and keyboard.
 * `busy` is the transient state while a save runs, which does disable it.
 */
function GuardedToggle({
  label,
  pressed,
  refusal,
  busy,
  className,
  onToggle,
  children,
}: {
  label: string;
  pressed: boolean;
  /** Why the core refuses the change, or `null` while the toggle works. */
  refusal: string | null;
  busy: boolean;
  className: string;
  onToggle: () => void;
  children: ReactNode;
}): ReactElement {
  const button = useRef<HTMLButtonElement>(null);
  const { describedBy, bubble } = useTooltip(button, refusal === null ? undefined : { label: refusal });
  return (
    <>
      <button
        ref={button}
        type="button"
        className={className}
        aria-label={label}
        aria-pressed={pressed}
        aria-disabled={refusal === null ? undefined : true}
        aria-describedby={describedBy}
        disabled={busy}
        onClick={() => {
          if (refusal === null) onToggle();
        }}
      >
        {children}
      </button>
      {bubble}
    </>
  );
}

/** Whether a model matches the search text, by its name or identifier. */
function matches(name: string, id: string, query: string): boolean {
  const needle = query.trim().toLowerCase();
  return needle === "" || name.toLowerCase().includes(needle) || id.toLowerCase().includes(needle);
}

/**
 * The Models section (VS Code's Language Models table): a search field over a compact table of the
 * provider's models, each with a show toggle, its name and its reasoning levels as chips that show
 * or hide that level. Shown choices are filled, hidden ones muted. The core owns eligibility and
 * the repair of defaults that become hidden, so a refused toggle is drawn disabled with its reason
 * in a tooltip. The provider reports no context size, so the table has no such column.
 */
export function ModelVisibilitySettings({ picker, onSaved }: ModelVisibilitySettingsProps): ReactElement {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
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

  const rows = picker?.rows.filter((row) => matches(row.model.display_name, row.model.id, query)) ?? [];
  return (
    <SettingsSection
      title="Models"
      description="Choose the models and reasoning levels that pickers offer."
      actions={<RowStatusView status={choice.status} />}
    >
      {picker === null || picker.rows.length === 0 ? (
        <p className="settings-caption">Refresh models to choose which are shown.</p>
      ) : (
        <>
          {picker.unavailable && (
            <InlineNotice severity="warning">
              None of the shown models is available. Show an available model or refresh models.
            </InlineNotice>
          )}
          <label className="settings-table-search">
            <Icon name="search" size={14} />
            <input
              type="search"
              aria-label="Search models"
              placeholder="Search models"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
            />
          </label>
          <div
            role="table"
            className="settings-table settings-model-table"
            aria-label="Models shown in pickers"
          >
            <div role="row" className="settings-table-head">
              <span role="columnheader">
                <span className="ps-visually-hidden">Shown</span>
              </span>
              <span role="columnheader">Name</span>
              <span role="columnheader">Reasoning</span>
            </div>
            {rows.map((row) => {
              const ref = { provider: row.model.provider, model_id: row.model.id };
              const key = agentModelKey(row.model);
              const name = row.model.display_name;
              return (
                <div
                  key={key}
                  role="row"
                  className="settings-table-row"
                  data-hidden={row.shown ? undefined : true}
                  data-selected={selected === key ? true : undefined}
                  onClick={() => {
                    setSelected(key);
                  }}
                >
                  <span role="cell" className="settings-table-cell">
                    <GuardedToggle
                      label={`Show ${name}`}
                      pressed={row.shown}
                      refusal={
                        row.can_toggle
                          ? null
                          : row.shown
                            ? "Keep at least one model shown"
                            : "This model cannot be shown"
                      }
                      busy={choice.busy}
                      className="settings-model-eye"
                      onToggle={() => {
                        choice.choose({ model: ref, effort: null, shown: !row.shown });
                      }}
                    >
                      <Icon name={row.shown ? "selected" : "unselected"} size={16} filled={row.shown} />
                    </GuardedToggle>
                  </span>
                  <span role="rowheader" className="settings-table-name">
                    <span className="settings-table-label" title={row.model.id}>
                      {name}
                    </span>
                  </span>
                  <span
                    role="cell"
                    className="settings-table-cell settings-reasoning-chips"
                    aria-label={`${name} reasoning levels`}
                  >
                    {row.reasoning.map((level) => (
                      <GuardedToggle
                        key={level.effort}
                        label={reasoningLabel(level.effort)}
                        pressed={level.shown}
                        refusal={
                          level.can_toggle
                            ? null
                            : level.shown
                              ? "Keep at least one reasoning level shown for this model"
                              : "This reasoning level cannot be shown"
                        }
                        busy={choice.busy}
                        className="settings-reasoning-chip"
                        onToggle={() => {
                          choice.choose({ model: ref, effort: level.effort, shown: !level.shown });
                        }}
                      >
                        {reasoningLabel(level.effort)}
                      </GuardedToggle>
                    ))}
                  </span>
                </div>
              );
            })}
          </div>
          {rows.length === 0 && <p className="settings-caption">No model matches “{query.trim()}”.</p>}
          {choice.status.kind === "failed" && (
            <div className="settings-row-notice">
              <InlineNotice>{choice.status.message}</InlineNotice>
              <Button onClick={choice.retry}>Retry</Button>
            </div>
          )}
        </>
      )}
    </SettingsSection>
  );
}
