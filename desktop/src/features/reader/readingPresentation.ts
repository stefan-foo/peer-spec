import type { ReaderFont } from "../../generated/bindings";
import type { ReadingPreferences } from "../../ipc/catalog";

/** The font stacks of the theme that the reading font choices build on. */
export interface ThemeFonts {
  /** The interface's text stack (System sans). */
  fontFamily: string;
  /** The interface's monospace stack. */
  monospaceFamily: string;
}

/** The theme's font stacks, which the frame cannot read from the page's CSS variables. */
export function themeFonts(): ThemeFonts {
  const style = getComputedStyle(document.documentElement);
  return {
    fontFamily: style.getPropertyValue("--font-family-ui").trim(),
    monospaceFamily: style.getPropertyValue("--font-family-mono").trim(),
  };
}

/** The reading fonts in the order Settings offers them, with their names. */
export const readerFontChoices: ReadonlyArray<{ value: ReaderFont; label: string }> = [
  { value: "system_sans", label: "Sans" },
  { value: "system_serif", label: "Serif" },
  { value: "monospace", label: "Monospace" },
  { value: "charter", label: "Charter" },
];

const serifStack = 'ui-serif, "Iowan Old Style", Georgia, "Times New Roman", serif';
const charterStack = 'Charter, "Bitstream Charter", "Sitka Text", Cambria, serif';

/** The CSS font stack of a reading font; the core stores the choice, each interface maps it. */
export function readerFontStack(font: ReaderFont, fonts: ThemeFonts): string {
  switch (font) {
    case "system_sans":
      return fonts.fontFamily;
    case "system_serif":
      return serifStack;
    case "monospace":
      return fonts.monospaceFamily;
    case "charter":
      return charterStack;
  }
}

/**
 * What a surface shows: a specification document or a discussion's messages. The two have their own
 * width setting (the line width and the discussion width); font, size and line spacing are shared.
 */
export type ReadingKind = "document" | "discussion";

/** The width preset a frame receives: a document's line width or a discussion's width. */
export type FrameMeasure = ReadingPreferences["reader_measure"] | ReadingPreferences["discussion_measure"];

/** The arguments of the renderer's `setPresentation` that carry the reading preferences. */
export interface FramePresentation {
  fontFamily: string;
  monospaceFamily: string;
  fontSize: number;
  measure: FrameMeasure;
  lineSpacing: ReadingPreferences["reader_line_spacing"];
  widthPercent: number | null;
}

/** The width setting of `kind`: a document's line width or a discussion's width. */
function kindWidth(
  reading: ReadingPreferences,
  kind: ReadingKind,
): Pick<FramePresentation, "measure" | "widthPercent"> {
  return kind === "document"
    ? { measure: reading.reader_measure, widthPercent: reading.reader_width_percent }
    : { measure: reading.discussion_measure, widthPercent: reading.discussion_width_percent };
}

/**
 * The reading preferences as the renderer frame receives them: the font, size and line spacing
 * every frame shares, and the width of `kind` (a document's line width or a discussion's width).
 */
export function framePresentation(
  reading: ReadingPreferences,
  fonts: ThemeFonts,
  kind: ReadingKind,
): FramePresentation {
  return {
    fontFamily: readerFontStack(reading.reader_font, fonts),
    monospaceFamily: fonts.monospaceFamily,
    fontSize: reading.reader_size,
    ...kindWidth(reading, kind),
    lineSpacing: reading.reader_line_spacing,
  };
}

/**
 * The fluid discussion column: the centred fluid column of the project pages (75% of the area, at
 * least 640 px and at most 1040 px), never wider than the area. The renderer's `fluid` measure is
 * the same expression (renderer/hosts/tauri.js).
 */
const fluidColumnWidth = "min(100%, clamp(640px, 75%, 1040px))";

/** A column of `measure`, or of `percent` of its area when that is set, as a CSS length capped by its area. */
export function columnWidth(measure: FrameMeasure, percent: number | null): string {
  if (percent !== null) return `${String(percent)}%`;
  if (measure === "fluid") return fluidColumnWidth;
  return { narrow: "60ch", medium: "70ch", wide: "100ch", full: "100%" }[measure];
}

/** The column width of `kind` as a CSS length, capped by its available area. */
export function readingColumnWidth(reading: ReadingPreferences, kind: ReadingKind): string {
  const { measure, widthPercent } = kindWidth(reading, kind);
  return columnWidth(measure, widthPercent);
}
