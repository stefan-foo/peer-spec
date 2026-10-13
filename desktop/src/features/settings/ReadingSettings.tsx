import { type ReactElement, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { InlineNotice, PopUpButton, SegmentedControl, Switch } from "../../components";
import type { ReaderFont, ReaderLineSpacing, ReaderMeasure } from "../../generated/bindings";
import {
  type ReadingPreferences,
  discussionTetherOf,
  readingPreferencesOf,
  updateDiscussionTether,
  updateReadingPreferences,
} from "../../ipc/catalog";
import {
  readingColumnWidth,
  readerFontChoices,
  readerFontStack,
  themeFonts,
} from "../reader/readingPresentation";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/** The size range the core accepts and the default (REQ-094.3). */
const sizeRange = { minimum: 12, maximum: 22 } as const;

const measures = [
  { value: "narrow", label: "Narrow" },
  { value: "medium", label: "Medium" },
  { value: "wide", label: "Wide" },
  { value: "full", label: "Full width" },
  { value: "custom", label: "Custom" },
] as const satisfies ReadonlyArray<{ value: ReaderMeasure | "custom"; label: string }>;

const lineSpacings = [
  { value: "compact", label: "Compact" },
  { value: "comfortable", label: "Comfortable" },
] as const satisfies ReadonlyArray<{ value: ReaderLineSpacing; label: string }>;

const previewLineHeight: Record<ReaderLineSpacing, number> = { compact: 1.45, comfortable: 1.6 };

const previewText =
  "An agent proposes each change as a reviewable edit. Accept it to update the specification, or reply to ask for another approach.";

/**
 * The Reading section of General (REQ-094.3, D11): font, size, line width and line spacing of
 * documents and discussion messages, with a live preview, and whether the open discussion is
 * connected to its passage (the discussion tether). Each control saves at once into the
 * presentation preferences; each size step updates the preview and saves immediately. The open
 * documents and messages follow the saved values.
 */
export function ReadingSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const font = useSavedChoice<ReaderFont>((value) => updateReadingPreferences({ reader_font: value }));
  const size = useSavedChoice<number>((value) => updateReadingPreferences({ reader_size: value }));
  const measure = useSavedChoice<{ preset: ReaderMeasure; percent: number | null }>((value) =>
    updateReadingPreferences({ reader_measure: value.preset, reader_width_percent: value.percent }),
  );
  const [percentText, setPercentText] = useState("80");
  const [percentError, setPercentError] = useState<string | null>(null);
  const spacing = useSavedChoice<ReaderLineSpacing>((value) =>
    updateReadingPreferences({ reader_line_spacing: value }),
  );
  const { load: loadFont } = font;
  const { load: loadSize } = size;
  const { load: loadMeasure } = measure;
  const { load: loadSpacing } = spacing;
  const tether = useSavedChoice<boolean>(updateDiscussionTether);
  const { load: loadTether } = tether;
  // Reads again when another window saved the presentation preferences.
  usePresentationPreferences((saved) => {
    const reading: ReadingPreferences = readingPreferencesOf(saved);
    setLoadFailure(null);
    loadFont(reading.reader_font);
    loadSize(reading.reader_size);
    loadMeasure({ preset: reading.reader_measure, percent: reading.reader_width_percent });
    if (reading.reader_width_percent !== null) setPercentText(String(reading.reader_width_percent));
    loadSpacing(reading.reader_line_spacing);
    loadTether(discussionTetherOf(saved));
  }, setLoadFailure);

  const shownSize = size.value;
  const savePercent = (): void => {
    const percent = Number(percentText);
    if (percentText.trim() === "" || !Number.isInteger(percent) || percent < 30 || percent > 100) {
      setPercentError("Enter a whole percentage from 30 to 100.");
      return;
    }
    setPercentError(null);
    if (measure.value !== null && measure.value.percent !== percent) {
      measure.choose({ preset: measure.value.preset, percent });
    }
  };

  return (
    <SettingsSection title="Reading" description="How specifications and discussion messages are laid out.">
      {font.value !== null && shownSize !== null && measure.value !== null && spacing.value !== null && (
        <>
          <SettingsRow
            label="Font"
            description="Used for specification documents and discussion messages."
            status={font.status}
            onRetry={font.retry}
          >
            <SegmentedControl<ReaderFont>
              label="Reading font"
              segments={readerFontChoices}
              value={font.value}
              disabled={font.busy}
              onChange={font.choose}
            />
          </SettingsRow>
          <SettingsRow
            label="Size"
            description="Ctrl + and Ctrl − zoom on top of this."
            status={size.status}
            onRetry={size.retry}
          >
            <span className="settings-size-stepper" role="group" aria-label="Reading size">
              <button
                type="button"
                aria-label="Decrease reading size"
                disabled={size.busy || shownSize <= sizeRange.minimum}
                onClick={() => {
                  size.choose(shownSize - 1);
                }}
              >
                −
              </button>
              <output className="settings-size-value">{shownSize} px</output>
              <button
                type="button"
                aria-label="Increase reading size"
                disabled={size.busy || shownSize >= sizeRange.maximum}
                onClick={() => {
                  size.choose(shownSize + 1);
                }}
              >
                +
              </button>
            </span>
          </SettingsRow>
          <SettingsRow label="Line width" status={measure.status} onRetry={measure.retry}>
            <PopUpButton<ReaderMeasure | "custom">
              label="Line width"
              options={measures}
              value={measure.value.percent === null ? measure.value.preset : "custom"}
              disabled={measure.busy}
              onChange={(value) => {
                setPercentError(null);
                if (value === "custom") {
                  setPercentText("80");
                  measure.choose({ preset: "full", percent: 80 });
                } else {
                  measure.choose({ preset: value, percent: null });
                }
              }}
            />
          </SettingsRow>
          {measure.value.percent !== null && (
            <SettingsRow
              label="Custom width"
              description="Percentage of the available reading area, from 30 to 100."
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
                  aria-label="Custom reading width percentage"
                  min={30}
                  max={100}
                  step={1}
                  value={percentText}
                  disabled={measure.busy}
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
          <SettingsRow label="Line spacing" status={spacing.status} onRetry={spacing.retry}>
            <SegmentedControl<ReaderLineSpacing>
              label="Line spacing"
              segments={lineSpacings}
              value={spacing.value}
              disabled={spacing.busy}
              onChange={spacing.choose}
            />
          </SettingsRow>
          <div
            className="settings-reading-preview"
            aria-label="Reading preview"
            style={{
              fontFamily: readerFontStack(font.value, themeFonts()),
              fontSize: `${String(shownSize)}px`,
              lineHeight: previewLineHeight[spacing.value],
              width: readingColumnWidth({
                reader_font: font.value,
                reader_size: shownSize,
                reader_measure: measure.value.preset,
                reader_width_percent: measure.value.percent,
                reader_line_spacing: spacing.value,
              }),
            }}
          >
            <div className="settings-reading-preview-heading">A specification is a conversation</div>
            <p>{previewText}</p>
          </div>
        </>
      )}
      {tether.value !== null && (
        <SettingsRow
          label="Connect open discussion to its passage"
          status={tether.status}
          onRetry={tether.retry}
        >
          <Switch
            label="Connect open discussion to its passage"
            checked={tether.value}
            disabled={tether.busy}
            onChange={tether.choose}
          />
        </SettingsRow>
      )}
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </SettingsSection>
  );
}
