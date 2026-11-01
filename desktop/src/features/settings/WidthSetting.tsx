import { type ReactElement, useCallback, useState } from "react";

import { InlineNotice, PopUpButton, type PopUpOption } from "../../components";
import { type SavedChoice, useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The width a Reading setting holds: a preset, or a custom percentage over it (`percent` set). */
export interface WidthValue<Preset extends string> {
  preset: Preset;
  percent: number | null;
}

/** The custom percentage a switch to "Custom" starts with. */
const initialPercent = 80;

/** The state of one width setting; see {@link useWidthSetting}. */
export interface WidthSettingState<Preset extends string> {
  choice: SavedChoice<WidthValue<Preset>>;
  /** The text of the custom percentage field. */
  percentText: string;
  setPercentText: (text: string) => void;
  /** Why the typed percentage was not saved; `null` when it is acceptable. */
  percentError: string | null;
  setPercentError: (message: string | null) => void;
  /** Sets the stored value after it was read; a stored custom percentage fills the field. */
  load: (stored: WidthValue<Preset>) => void;
}

/**
 * The state of a width setting (the document line width or the discussion width): a saved choice of
 * preset and optional custom percentage, and the percentage field's text and error. `save` writes
 * one value to the presentation preferences.
 */
export function useWidthSetting<Preset extends string>(
  save: (value: WidthValue<Preset>) => Promise<void>,
): WidthSettingState<Preset> {
  const choice = useSavedChoice<WidthValue<Preset>>(save);
  const [percentText, setPercentText] = useState(String(initialPercent));
  const [percentError, setPercentError] = useState<string | null>(null);
  const { load: loadChoice } = choice;
  const load = useCallback(
    (stored: WidthValue<Preset>): void => {
      loadChoice(stored);
      if (stored.percent !== null) setPercentText(String(stored.percent));
    },
    [loadChoice],
  );
  return { choice, percentText, setPercentText, percentError, setPercentError, load };
}

/**
 * A width setting as two rows: a pop-up of presets and "Custom", and, while a custom percentage is
 * chosen, the Custom width row with its percentage field (30 to 100, saved when the field loses
 * focus or on Return; an invalid entry is refused with a notice and never clamped). Each change is
 * saved at once.
 */
export function WidthSetting<Preset extends string>({
  label,
  customAriaLabel,
  presets,
  customPreset,
  setting,
}: {
  /** The pop-up row's label and accessible name. */
  label: string;
  /** The accessible name of the percentage field. */
  customAriaLabel: string;
  presets: ReadonlyArray<PopUpOption<Preset | "custom">>;
  /** The preset kept underneath while a custom percentage is chosen. */
  customPreset: Preset;
  setting: WidthSettingState<Preset>;
}): ReactElement | null {
  const { choice, percentText, setPercentText, percentError, setPercentError } = setting;
  if (choice.value === null) return null;
  const { preset, percent } = choice.value;
  const savePercent = (): void => {
    const next = Number(percentText);
    if (percentText.trim() === "" || !Number.isInteger(next) || next < 30 || next > 100) {
      setPercentError("Enter a whole percentage from 30 to 100.");
      return;
    }
    setPercentError(null);
    if (percent !== next) choice.choose({ preset, percent: next });
  };
  return (
    <>
      <SettingsRow label={label} status={choice.status} onRetry={choice.retry}>
        <PopUpButton<Preset | "custom">
          label={label}
          options={presets}
          value={percent === null ? preset : "custom"}
          disabled={choice.busy}
          onChange={(value) => {
            setPercentError(null);
            if (value === "custom") {
              setPercentText(String(initialPercent));
              choice.choose({ preset: customPreset, percent: initialPercent });
            } else {
              choice.choose({ preset: value, percent: null });
            }
          }}
        />
      </SettingsRow>
      {percent !== null && (
        <SettingsRow
          label="Custom width"
          info={{
            title: "About custom width",
            details: "A percentage of the available area, from 30 to 100.",
          }}
        >
          <form
            onSubmit={(event) => {
              event.preventDefault();
              savePercent();
            }}
          >
            <input
              type="number"
              className="settings-text-input"
              aria-label={customAriaLabel}
              min={30}
              max={100}
              step={1}
              value={percentText}
              disabled={choice.busy}
              aria-invalid={percentError !== null}
              onChange={(event) => {
                setPercentText(event.target.value);
                setPercentError(null);
              }}
              onBlur={savePercent}
            />
            <span aria-hidden="true"> %</span>
          </form>
          {percentError !== null && <InlineNotice>{percentError}</InlineNotice>}
        </SettingsRow>
      )}
    </>
  );
}
