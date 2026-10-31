import { type ReactElement, useState } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { InlineNotice, SegmentedControl, Switch } from "../../components";
import type {
  DiscussionMeasure,
  ReaderFont,
  ReaderLineSpacing,
  ReaderMeasure,
} from "../../generated/bindings";
import {
  type ReadingPreferences,
  discussionTetherOf,
  readingPreferencesOf,
  updateDiscussionTether,
  updateReadingPreferences,
} from "../../ipc/catalog";
import { columnWidth, readerFontChoices, readerFontStack, themeFonts } from "../reader/readingPresentation";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";
import { useWidthSetting, WidthSetting } from "./WidthSetting";

/** The size range the core accepts and the default (REQ-094.3). */
const sizeRange = { minimum: 12, maximum: 22 } as const;

const measures = [
  { value: "narrow", label: "Narrow" },
  { value: "medium", label: "Medium" },
  { value: "wide", label: "Wide" },
  { value: "full", label: "Full width" },
  { value: "custom", label: "Custom" },
] as const satisfies ReadonlyArray<{ value: ReaderMeasure | "custom"; label: string }>;

const discussionMeasures = [
  { value: "fluid", label: "Fit window" },
  { value: "narrow", label: "Narrow" },
  { value: "medium", label: "Medium" },
  { value: "wide", label: "Wide" },
  { value: "full", label: "Full width" },
  { value: "custom", label: "Custom" },
] as const satisfies ReadonlyArray<{ value: DiscussionMeasure | "custom"; label: string }>;

const zoomInShortcut = commandShortcutLabel("zoom_in");
const zoomOutShortcut = commandShortcutLabel("zoom_out");

const lineSpacings = [
  { value: "compact", label: "Compact" },
  { value: "comfortable", label: "Comfortable" },
] as const satisfies ReadonlyArray<{ value: ReaderLineSpacing; label: string }>;

const previewLineHeight: Record<ReaderLineSpacing, number> = { compact: 1.45, comfortable: 1.6 };

const previewText =
  "An agent proposes each change as a reviewable edit. Accept it to update the specification, or reply to ask for another approach.";

/**
 * The Reading section of General (REQ-094.3, D11): font, size and line spacing of documents and
 * discussion messages, the line width of documents and the width of the discussion column, with a
 * live preview of the document text, and whether the open discussion is
 * connected to its passage (the discussion tether). Each control saves at once into the
 * presentation preferences; each size step updates the preview and saves immediately. The open
 * documents and messages follow the saved values.
 */
export function ReadingSettings(): ReactElement {
  const [loadFailure, setLoadFailure] = useState<string | null>(null);
  const font = useSavedChoice<ReaderFont>((value) => updateReadingPreferences({ reader_font: value }));
  const size = useSavedChoice<number>((value) => updateReadingPreferences({ reader_size: value }));
  const measure = useWidthSetting<ReaderMeasure>((value) =>
    updateReadingPreferences({ reader_measure: value.preset, reader_width_percent: value.percent }),
  );
  const discussionWidth = useWidthSetting<DiscussionMeasure>((value) =>
    updateReadingPreferences({ discussion_measure: value.preset, discussion_width_percent: value.percent }),
  );
  const spacing = useSavedChoice<ReaderLineSpacing>((value) =>
    updateReadingPreferences({ reader_line_spacing: value }),
  );
  const { load: loadFont } = font;
  const { load: loadSize } = size;
  const { load: loadMeasure } = measure;
  const { load: loadDiscussionWidth } = discussionWidth;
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
    loadDiscussionWidth({ preset: reading.discussion_measure, percent: reading.discussion_width_percent });
    loadSpacing(reading.reader_line_spacing);
    loadTether(discussionTetherOf(saved));
  }, setLoadFailure);

  const shownSize = size.value;
  return (
    <SettingsSection
      title="Reading"
      info={{
        title: "About reading",
        details:
          "Font, size and line spacing apply to specification documents and discussion messages. Line width applies to documents; Discussion width applies to the conversation column of discussions.",
      }}
    >
      {font.value !== null &&
        shownSize !== null &&
        measure.choice.value !== null &&
        discussionWidth.choice.value !== null &&
        spacing.value !== null && (
          <>
            <SettingsRow label="Font" status={font.status} onRetry={font.retry}>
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
              info={{
                title: "About size",
                details: `${zoomInShortcut} and ${zoomOutShortcut} zoom on top of this.`,
              }}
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
            <WidthSetting<ReaderMeasure>
              label="Line width"
              customAriaLabel="Custom reading width percentage"
              presets={measures}
              customPreset="full"
              setting={measure}
            />
            <WidthSetting<DiscussionMeasure>
              label="Discussion width"
              customAriaLabel="Custom discussion width percentage"
              presets={discussionMeasures}
              customPreset="full"
              setting={discussionWidth}
            />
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
                width: columnWidth(measure.choice.value.preset, measure.choice.value.percent),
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
