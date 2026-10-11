import { type ReactElement, useEffect } from "react";

import { Button, Icon, PopUpButton } from "../../components";
import type { AgentModel } from "../../generated/bindings";
import { type ModelPair, describeChoice, pairForModel } from "./agentChoice";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow, type SettingsRowProps } from "./SettingsRow";

/** The saved choice as the row keeps it; `pair` is `null` while none is saved. */
interface Slot {
  pair: ModelPair | null;
}

/** Props of {@link ModelDefaultRow}. */
export interface ModelDefaultRowProps {
  label: string;
  description?: string;
  info?: SettingsRowProps["info"];
  /** The saved choice; `undefined` while it is read, `null` when none is saved. */
  saved: ModelPair | null | undefined;
  /** The models of the last discovery; `null` before any. */
  models: readonly AgentModel[] | null;
  /** A discovery is running, which the model list is about to change. */
  discovering: boolean;
  /** Persists one valid pair and rejects when it was not saved. */
  write: (pair: ModelPair) => Promise<void>;
  /** The discussion default to offer as a copy while this choice is unset. */
  copyFrom?: ModelPair | null | undefined;
}

/**
 * One model and reasoning pair that saves when either pop-up changes. Choosing a model resets the
 * effort to the model's default, so a saved pair is always valid. A saved model the provider no
 * longer lists stays selected and marked, never replaced. While nothing is saved the row can copy
 * the discussion default from a button in the row (a copy, labelled as one; the core has no
 * inheritance, so there is no "same as Discussions" choice).
 */
export function ModelDefaultRow({
  label,
  description,
  info,
  saved,
  models,
  discovering,
  write,
  copyFrom = null,
}: ModelDefaultRowProps): ReactElement {
  const choice = useSavedChoice<Slot>((slot) => {
    if (slot.pair === null) return Promise.reject(new Error("Choose a model."));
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

  return (
    <SettingsRow
      layout="table"
      label={label}
      description={description}
      info={info}
      status={choice.status}
      onRetry={choice.retry}
    >
      {saved === null && copyFrom !== null && (
        <Button
          size="small"
          disabled={choice.busy}
          onClick={() => {
            choice.choose({ pair: copyFrom });
          }}
        >
          Copy discussion default
        </Button>
      )}
      <span className="agent-model-choice">
        {view.unavailable && (
          <span className="agent-model-warning" role="img" aria-label="Saved model unavailable">
            <Icon name="warning" size={14} filled />
          </span>
        )}
        <PopUpButton<string>
          label={`${label} model`}
          options={view.modelOptions}
          value={view.modelValue}
          disabled={locked}
          onChange={(key) => {
            const next = pairForModel(loadedModels, key);
            if (next !== undefined) choice.choose({ pair: next });
          }}
        />
        <PopUpButton<string>
          label={`${label} reasoning`}
          options={view.effortOptions}
          value={view.effortValue}
          disabled={locked || pair === null || view.unavailable}
          onChange={(effort) => {
            if (pair !== null) choice.choose({ pair: { ...pair, reasoning_effort: effort } });
          }}
        />
      </span>
    </SettingsRow>
  );
}
