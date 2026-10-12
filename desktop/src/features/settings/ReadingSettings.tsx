import { type ReactElement, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { InlineNotice, PopUpButton, SegmentedControl } from "../../components";
import type { ReaderFont, ReaderLineSpacing, ReaderMeasure } from "../../generated/bindings";
import { type ReadingPreferences, readingPreferencesOf, updateReadingPreferences } from "../../ipc/catalog";
import { readerFontChoices, readerFontStack, themeFonts } from "../reader/readingPresentation";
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
] as const satisfies ReadonlyArray<{ value: ReaderMeasure; label: string }>;

const lineSpacings = [
  { value: "compact", label: "Compact" },
  { value: "comfortable", label: "Comfortable" },
] as const satisfies ReadonlyArray<{ value: ReaderLineSpacing; label: string }>;

/**
 * The preview's maximum width, as the renderer's `narrow`, `medium` and `wide` (60, 70, 90 characters);
 * `full` sets none, as the renderer's column fills the frame.
 */
const previewMaxWidth: Record<ReaderMeasure, string> = {
  narrow: "calc(60ch + 40px)",
  medium: "calc(70ch + 40px)",
  wide: "calc(90ch + 40px)",
  full: "none",
};
const previewLineHeight: Record<ReaderLineSpacing, number> = { compact: 1.45, comfortable: 1.6 };

const previewText =
  "An agent proposes each change as a reviewable edit. Accept it to update the specification, or reply to ask for another approach.";

/**
 * The Reading section of General (REQ-094.3, D11): font, size, line width and line spacing of
 * documents and discussion messages, with a live preview. Each control saves at once into the
 * presentation preferences; the size shows its value in the preview while it moves and saves when it
 * is released. The open documents and messages follow the saved values.
 */
export function ReadingSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const font = useSavedChoice<ReaderFont>((value) => updateReadingPreferences({ reader_font: value }));
  const size = useSavedChoice<number>((value) => updateReadingPreferences({ reader_size: value }));
  const measure = useSavedChoice<ReaderMeasure>((value) =>
    updateReadingPreferences({ reader_measure: value }),
  );
  const spacing = useSavedChoice<ReaderLineSpacing>((value) =>
    updateReadingPreferences({ reader_line_spacing: value }),
  );
  const { load: loadFont } = font;
  const { load: loadSize } = size;
  const { load: loadMeasure } = measure;
  const { load: loadSpacing } = spacing;
  // Reads again when another window saved the presentation preferences.
  usePresentationPreferences((saved) => {
    const reading: ReadingPreferences = readingPreferencesOf(saved);
    setLoadFailure(null);
    loadFont(reading.reader_font);
    loadSize(reading.reader_size);
    loadMeasure(reading.reader_measure);
    loadSpacing(reading.reader_line_spacing);
  }, setLoadFailure);

  const shownSize = size.value;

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
            <PopUpButton<ReaderMeasure>
              label="Line width"
              options={measures}
              value={measure.value}
              disabled={measure.busy}
              onChange={measure.choose}
            />
          </SettingsRow>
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
              maxWidth: previewMaxWidth[measure.value],
            }}
          >
            <div className="settings-reading-preview-heading">A specification is a conversation</div>
            <p>{previewText}</p>
          </div>
        </>
      )}
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </SettingsSection>
  );
}
