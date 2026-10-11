import { type ReactElement, useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { InlineNotice, PopUpButton, SegmentedControl } from "../../components";
import type { ReaderFont, ReaderLineSpacing, ReaderMeasure } from "../../generated/bindings";
import {
  type ReadingPreferences,
  presentationPreferences,
  readingPreferencesOf,
  updateReadingPreferences,
} from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";
import { readerFontChoices, readerFontStack, themeFonts } from "../reader/readingPresentation";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The size range the core accepts and the default (REQ-094.3). */
const sizeRange = { minimum: 12, maximum: 22 } as const;

const measures = [
  { value: "narrow", label: "Narrow" },
  { value: "medium", label: "Medium" },
  { value: "wide", label: "Wide" },
] as const satisfies ReadonlyArray<{ value: ReaderMeasure; label: string }>;

const lineSpacings = [
  { value: "compact", label: "Compact" },
  { value: "comfortable", label: "Comfortable" },
] as const satisfies ReadonlyArray<{ value: ReaderLineSpacing; label: string }>;

/** The preview's line width in characters, as the renderer's `narrow`, `medium` and `wide` (60, 70, 90). */
const previewMeasure: Record<ReaderMeasure, string> = { narrow: "60ch", medium: "70ch", wide: "90ch" };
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
  // Another window saved the presentation preferences.
  const settingsRevision = useSettingsRevision("Presentation");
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
  // The size the slider shows while it moves, and whether the person let go of it. A released size
  // is saved as soon as the previous write finished, so quick key presses are all kept.
  const [moving, setMoving] = useState<{ size: number; released: boolean } | null>(null);
  const { busy: sizeBusy, choose: chooseSize, value: savedSize } = size;
  useEffect(() => {
    if (moving === null || !moving.released || sizeBusy) return;
    if (moving.size !== savedSize) chooseSize(moving.size);
    // The write is the only thing left to wait for; the slider then shows the saved size.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setMoving(null);
  }, [moving, sizeBusy, savedSize, chooseSize]);

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    presentationPreferences()
      .then((saved) => {
        if (!current) return;
        const reading: ReadingPreferences = readingPreferencesOf(saved);
        setLoadFailure(null);
        loadFont(reading.reader_font);
        loadSize(reading.reader_size);
        loadMeasure(reading.reader_measure);
        loadSpacing(reading.reader_line_spacing);
      })
      .catch((error: unknown) => {
        if (current) setLoadFailure(describeFailure(error));
      });
    return () => {
      current = false;
    };
  }, [settingsRevision, loadFont, loadSize, loadMeasure, loadSpacing]);

  const shownSize = moving?.size ?? size.value;
  const releaseSize = (): void => {
    setMoving((current) => (current === null ? null : { ...current, released: true }));
  };

  return (
    <>
      <div className="settings-heading">
        <h3>Reading</h3>
      </div>
      {font.value !== null && shownSize !== null && measure.value !== null && spacing.value !== null && (
        <>
          <SettingsRow label="Font" status={font.status} onRetry={font.retry}>
            <PopUpButton<ReaderFont>
              label="Reading font"
              options={readerFontChoices}
              value={font.value}
              disabled={font.busy}
              onChange={font.choose}
            />
          </SettingsRow>
          <SettingsRow label="Size" status={size.status} onRetry={size.retry}>
            <span className="settings-size">
              <input
                type="range"
                className="settings-slider"
                aria-label="Reading size"
                aria-valuetext={`${String(shownSize)} pixels`}
                min={sizeRange.minimum}
                max={sizeRange.maximum}
                step={1}
                value={shownSize}
                onChange={(event) => {
                  setMoving({ size: Number(event.target.value), released: false });
                }}
                onPointerUp={releaseSize}
                onKeyUp={releaseSize}
                onBlur={releaseSize}
              />
              <output className="settings-size-value">{shownSize} px</output>
            </span>
          </SettingsRow>
          <SettingsRow label="Line width" status={measure.status} onRetry={measure.retry}>
            <SegmentedControl<ReaderMeasure>
              label="Line width"
              segments={measures}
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
          <p
            className="settings-reading-preview"
            aria-label="Reading preview"
            style={{
              fontFamily: readerFontStack(font.value, themeFonts()),
              fontSize: `${String(shownSize)}px`,
              lineHeight: previewLineHeight[spacing.value],
              maxWidth: previewMeasure[measure.value],
            }}
          >
            {previewText}
          </p>
        </>
      )}
      {loadFailure !== null && <InlineNotice>{loadFailure}</InlineNotice>}
    </>
  );
}
