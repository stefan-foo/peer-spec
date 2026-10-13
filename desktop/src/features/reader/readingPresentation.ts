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

/** The arguments of the renderer's `setPresentation` that carry the reading preferences. */
export interface FramePresentation {
  fontFamily: string;
  monospaceFamily: string;
  fontSize: number;
  measure: ReadingPreferences["reader_measure"];
  lineSpacing: ReadingPreferences["reader_line_spacing"];
  widthPercent: number | null;
}

/** The reading preferences as the renderer frame receives them (documents and messages alike). */
export function framePresentation(reading: ReadingPreferences, fonts: ThemeFonts): FramePresentation {
  return {
    fontFamily: readerFontStack(reading.reader_font, fonts),
    monospaceFamily: fonts.monospaceFamily,
    fontSize: reading.reader_size,
    measure: reading.reader_measure,
    widthPercent: reading.reader_width_percent,
    lineSpacing: reading.reader_line_spacing,
  };
}

/** The shared specification and discussion column width, capped by its available area. */
export function readingColumnWidth(reading: ReadingPreferences): string {
  if (reading.reader_width_percent !== null) return `${String(reading.reader_width_percent)}%`;
  return { narrow: "60ch", medium: "70ch", wide: "100ch", full: "100%" }[reading.reader_measure];
}
