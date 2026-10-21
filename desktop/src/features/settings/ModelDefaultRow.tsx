import { type ReactElement, useEffect } from "react";

import { Button, Icon, InfoButton, InlineNotice, PopUpButton } from "../../components";
import type { AgentModel } from "../../generated/bindings";
import { type ModelPair, agentModelKey, describeChoice } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { RowStatusView, type SettingsRowProps } from "./SettingsRow";

/** The saved choice as the row keeps it; `pair` is `null` while none is saved. */
interface Slot {
  pair: ModelPair | null;
}

/** Props of {@link ModelDefaultRow}. */
export interface ModelDefaultRowProps {
  label: string;
  info?: SettingsRowProps["info"];
  /** The saved choice; `undefined` while it is read, `null` when none is saved. */
  saved: ModelPair | null | undefined;
  /** The models of the last discovery; `null` before any. */
  models: readonly AgentModel[] | null;
  /** A discovery is running, which the model list is about to change. */
  discovering: boolean;
  /** Persists one valid pair and rejects when it was not saved. */
  write: (pair: ModelPair | null) => Promise<void>;
  /** Offers an inherited app default as the first model choice. */
  inherit?: boolean;
}

/**
 * One row of the default models table (Used for, Model, Reasoning): a model and reasoning pair that
 * saves when either pop-up changes. `saved` carries the level the core reports the choice runs at.
 * Choosing a model starts at that model's default level. A saved model the provider no
 * longer lists is marked unavailable. Auxiliary rows offer Same as Discussions first and save
 * inheritance explicitly; their reasoning follows Discussions and has no separate selection.
 */
export function ModelDefaultRow({
  label,
  info,
  saved,
  models,
  discovering,
  write,
  inherit = false,
}: ModelDefaultRowProps): ReactElement {
  const choice = useSavedChoice<Slot>((slot) => {
    return write(slot.pair);
  });
  const { load } = choice;
  useEffect(() => {
    if (saved !== undefined) load({ pair: saved });
  }, [saved, load]);

  const pair = choice.value?.pair ?? null;
  const view = describeChoice(pair, models);
  const loadedModels = models ?? [];
  const locked = choice.busy || discovering || models === null;
  const inherited = inherit && pair === null;
  const modelOptions = inherit
    ? [
        { value: "inherit", label: "Same as Discussions" },
        ...view.modelOptions.filter((option) => option.value !== "" || !inherited),
      ]
    : view.modelOptions;
  const singleModel =
    !inherit && pair !== null && !view.unavailable && models !== null && view.modelOptions.length === 1;
  const singleEffort =
    !inherited && models !== null && view.effortValue !== "" && view.effortOptions.length === 1;

  return (
    <div role="row" className="settings-table-row">
      <div role="rowheader" className="settings-table-name">
        <span className="settings-table-label">{label}</span>
        {info !== undefined && <InfoButton title={info.title} details={info.details} />}
        <RowStatusView status={choice.status} />
      </div>
      <div role="cell" className="settings-table-cell">
        {view.unavailable && (
          <span className="agent-model-warning" role="img" aria-label="Saved model unavailable">
            <Icon name="warning" size={14} filled />
          </span>
        )}
        {singleModel ? (
          <span className="agent-model-name" title={view.modelOptions[0]?.label}>
            {view.modelOptions[0]?.label}
          </span>
        ) : (
          <PopUpButton<string>
            label={`${label} model`}
            options={modelOptions}
            value={inherited ? "inherit" : view.modelValue}
            disabled={locked}
            onChange={(key) => {
              if (inherit && key === "inherit") {
                choice.choose({ pair: null });
                return;
              }
              const model = loadedModels.find((candidate) => agentModelKey(candidate) === key);
              // A newly chosen default starts at the model's own default level.
              if (model !== undefined)
                choice.choose({
                  pair: {
                    model: { provider: model.provider, model_id: model.id },
                    reasoning_effort: model.default_reasoning_effort,
                  },
                });
            }}
          />
        )}
      </div>
      <div role="cell" className="settings-table-cell">
        {view.effortOptions.length === 0 ? (
          <span className="agent-model-name">—</span>
        ) : singleEffort ? (
          <span className="agent-model-name">{view.effortOptions[0]?.label}</span>
        ) : (
          <PopUpButton<string>
            label={`${label} reasoning`}
            options={inherited ? [{ value: "", label: "—" }] : view.effortOptions}
            value={inherited ? "" : view.effortValue}
            disabled={locked || pair === null || view.unavailable}
            onChange={(effort) => {
              if (pair !== null) choice.choose({ pair: { ...pair, reasoning_effort: effort } });
            }}
          />
        )}
      </div>
      {choice.status.kind === "failed" && (
        <div role="cell" aria-colspan={3} className="settings-table-notice">
          <InlineNotice>{choice.status.message}</InlineNotice>
          <Button onClick={choice.retry}>Retry</Button>
        </div>
      )}
    </div>
  );
}
