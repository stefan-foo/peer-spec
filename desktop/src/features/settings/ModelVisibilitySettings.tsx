import { type ReactElement, type ReactNode, useEffect, useState } from "react";

import { Button, Icon, InlineNotice, ModalDialog } from "../../components";
import type { ModelPickerState, ModelRef, ProviderKind, ProviderStatus } from "../../generated/bindings";
import { setProviderModelsShown, toggleModelVisibility } from "../../ipc/agentSettings";
import { agentModelKey, hasReasoningLevels, reasoningLabel } from "./agentChoice";
import { useCollapsedModelGroups } from "./collapsedModelGroups";
import { modelGroups } from "./modelGroups";
import { ModelProviderGroup } from "./ModelProviderGroup";
import { providerNames, providerNotReadyReason } from "./providerState";
import { useSavedChoice } from "./savedChoice";
import { RowStatusView } from "./SettingsRow";
import { useRefusal } from "./useRefusal";

/** One change to the picker choices: a model or one of its levels, or every model of a provider. */
type VisibilityEdit =
  | { kind: "model"; model: ModelRef; effort: string | null; shown: boolean }
  | { kind: "provider"; provider: ProviderKind; shown: boolean };

/** Core-owned picker rows and the providers' statuses; saving refreshes the shared picker snapshot. */
export interface ModelVisibilitySettingsProps {
  picker: ModelPickerState | null;
  /** What the core reports for each provider; `undefined` until the providers were checked. */
  providers: readonly ProviderStatus[] | undefined;
  onSaved: () => Promise<void>;
  /** Opens the Providers page with that provider selected. */
  onOpenProvider: (provider: ProviderKind) => void;
  onClose: () => void;
}

/**
 * A show/hide toggle the core may refuse (hiding the last model, or a model's last level). A refused
 * toggle stays focusable and keeps its place, drawn disabled, and says why in its tooltip. It is
 * also unavailable while a save runs (`busy`). Both use `aria-disabled` rather than `disabled`, so the
 * tooltip stays reachable and keyboard focus stays on the toggle that was just pressed.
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
  const { ref, describedBy, bubble } = useRefusal(refusal);
  const unavailable = refusal !== null || busy;
  return (
    <>
      <button
        ref={ref}
        type="button"
        className={className}
        aria-label={label}
        aria-pressed={pressed}
        aria-disabled={unavailable || undefined}
        aria-describedby={describedBy}
        onClick={() => {
          if (!unavailable) onToggle();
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
 * The Manage models sheet (VS Code's Language Models table, SPEC-021 D4, SPEC-035 A9): a search field
 * over compact tables of each provider's models, grouped by provider. Each model has a show toggle, its name and
 * its reasoning levels as chips that show or hide that level. Shown choices are filled, hidden
 * ones muted. A group collapses (kept per person in the presentation preferences) and has a toggle for all of its models, saved
 * as one write. The core owns eligibility and the repair of defaults that become hidden, so a
 * refused toggle is drawn disabled with its reason in a tooltip. The provider reports no context
 * size, so the table has no such column.
 */
export function ModelVisibilitySettings({
  picker,
  providers,
  onSaved,
  onOpenProvider,
  onClose,
}: ModelVisibilitySettingsProps): ReactElement {
  const [query, setQuery] = useState("");
  const [collapseFailure, setCollapseFailure] = useState<string | null>(null);
  const collapsedGroups = useCollapsedModelGroups(setCollapseFailure);
  const allRows = picker?.rows;
  const choice = useSavedChoice<VisibilityEdit>(async (edit) => {
    if (edit.kind === "model") {
      await toggleModelVisibility(edit.model, edit.effort, edit.shown);
    } else {
      await setProviderModelsShown(edit.provider, edit.shown);
    }
    await onSaved();
  });
  const { load } = choice;
  useEffect(() => {
    const first = picker?.rows[0];
    if (first !== undefined)
      load({
        kind: "model",
        model: { provider: first.model.provider, model_id: first.model.id },
        effort: null,
        shown: first.shown,
      });
  }, [picker, load]);

  const searching = query.trim() !== "";
  const groups = modelGroups(allRows ?? [], picker?.groups ?? [], providers ?? []);
  const found = groups.map((group) => ({
    group,
    rows: group.rows.filter((row) => matches(row.model.display_name, row.model.id, query)),
  }));
  const hasModels = allRows !== undefined && allRows.length > 0;
  return (
    <ModalDialog
      title="Models shown in pickers"
      onCancel={onClose}
      dismissOnOutsidePress
      className="manage-models-dialog"
    >
      <div className="dialog-form">
        {picker?.unavailable === true && (
          <InlineNotice severity="warning">
            None of the shown models is available. Show an available model or refresh models.
          </InlineNotice>
        )}
        {hasModels && (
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
        )}
        <div role="group" aria-label="Models shown in pickers" className="settings-model-groups">
          {found.map(({ group, rows }) => {
            if (searching && rows.length === 0) return null;
            const { provider, status, counts } = group;
            const reason = status === undefined ? null : providerNotReadyReason(status);
            const shown = counts?.shown ?? 0;
            const total = counts?.total ?? 0;
            const allShown = shown === total;
            return (
              <ModelProviderGroup
                key={provider}
                provider={provider}
                shown={shown}
                total={total}
                // A search lists its matches whatever was collapsed; the choice is kept for afterwards.
                expanded={searching || !collapsedGroups.collapsed.has(provider)}
                onExpandedChange={(expanded) => {
                  setCollapseFailure(null);
                  collapsedGroups.setCollapsed(provider, !expanded);
                }}
                modelSource={status?.model_source ?? null}
                toggle={{
                  allShown,
                  refusal:
                    allShown && counts?.can_hide_all === false ? "Keep at least one model shown" : null,
                  onToggle: () => {
                    choice.choose({ kind: "provider", provider, shown: !allShown });
                  },
                }}
                notReady={
                  reason === null
                    ? null
                    : {
                        reason,
                        onOpenProvider: () => {
                          onOpenProvider(provider);
                        },
                      }
                }
              >
                <div
                  role="table"
                  className="settings-table settings-model-table"
                  aria-label={`${providerNames[provider]} models`}
                >
                  <div role="row" className="ps-visually-hidden">
                    <span role="columnheader">Shown</span>
                    <span role="columnheader">Name</span>
                    <span role="columnheader">Reasoning</span>
                  </div>
                  {rows.map((row) => {
                    const ref = { provider: row.model.provider, model_id: row.model.id };
                    const name = row.model.display_name;
                    return (
                      <div
                        key={agentModelKey(row.model)}
                        role="row"
                        className="settings-table-row"
                        data-hidden={row.shown ? undefined : true}
                      >
                        <span role="cell" className="settings-table-cell">
                          <GuardedToggle
                            label={`Show ${name}`}
                            pressed={row.shown}
                            refusal={row.can_toggle ? null : "Keep at least one model shown"}
                            busy={choice.busy}
                            className="settings-model-eye"
                            onToggle={() => {
                              choice.choose({ kind: "model", model: ref, effort: null, shown: !row.shown });
                            }}
                          >
                            <Icon name={row.shown ? "shown" : "hidden"} size={16} />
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
                          {!hasReasoningLevels(row.model) && <span>—</span>}
                          {(hasReasoningLevels(row.model) ? row.reasoning : []).map((level) => (
                            <GuardedToggle
                              key={level.effort}
                              label={reasoningLabel(level.effort)}
                              pressed={level.shown}
                              refusal={
                                level.can_toggle
                                  ? null
                                  : row.shown
                                    ? "Keep at least one reasoning level shown for this model"
                                    : "Show this model to choose its reasoning levels"
                              }
                              busy={choice.busy}
                              className="settings-reasoning-chip"
                              onToggle={() => {
                                choice.choose({
                                  kind: "model",
                                  model: ref,
                                  effort: level.effort,
                                  shown: !level.shown,
                                });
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
              </ModelProviderGroup>
            );
          })}
        </div>
        {searching && found.every(({ rows }) => rows.length === 0) && (
          <p className="settings-caption">No model matches “{query.trim()}”.</p>
        )}
        {collapseFailure !== null && <InlineNotice>{collapseFailure}</InlineNotice>}
        {choice.status.kind === "failed" && (
          <div className="settings-row-notice">
            <InlineNotice>{choice.status.message}</InlineNotice>
            <Button onClick={choice.retry}>Retry</Button>
          </div>
        )}
        <div className="dialog-actions">
          <span className="dialog-status">
            <RowStatusView status={choice.status} />
          </span>
          <Button variant="prominent" onClick={onClose} autoFocus>
            Done
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
