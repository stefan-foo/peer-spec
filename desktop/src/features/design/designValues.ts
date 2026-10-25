/**
 * The values the properties panel and Tweaks show and offer (SPEC-024 REQ-180.2, REQ-180.5,
 * design §25): which property each row edits, which of the design's custom properties fit it, the
 * value several elements share ("Mixed" when they differ) and the small conversions the native
 * controls need. Pure; the core checks every value it writes.
 */
import type { ComputedStyles, CustomProperty, StyleProperty } from "../../generated/bindings";

/** How a row's free value is edited. */
export type ValueKind = "colour" | "length" | "family" | "weight" | "text";

/** One row of the properties panel. */
export interface PanelProperty {
  property: StyleProperty;
  /** The CSS name the frame previews it under. */
  css: string;
  label: string;
  /** Where the frame reports its computed value. */
  computed: keyof ComputedStyles;
  kind: ValueKind;
  /** Which custom properties fit it, by name; colours fit by kind instead. */
  tokens: RegExp | "colour";
}

/** The sections of the panel and their rows (D45 as trimmed by D58: no width and height). */
export const panelSections: readonly { title: string; rows: readonly PanelProperty[] }[] = [
  {
    title: "Text",
    rows: [
      { property: "FontFamily", css: "font-family", label: "Font", computed: "font_family", kind: "family", tokens: /^--font(?!-size|-weight)/ },
      { property: "FontSize", css: "font-size", label: "Size", computed: "font_size", kind: "length", tokens: /^--(text|font-size)/ },
      { property: "FontWeight", css: "font-weight", label: "Weight", computed: "font_weight", kind: "weight", tokens: /^--(font-weight|weight)/ },
      { property: "LineHeight", css: "line-height", label: "Line height", computed: "line_height", kind: "length", tokens: /^--(leading|line-height)/ },
      { property: "Color", css: "color", label: "Colour", computed: "color", kind: "colour", tokens: "colour" },
    ],
  },
  {
    title: "Fill",
    rows: [
      { property: "BackgroundColor", css: "background-color", label: "Background", computed: "background_color", kind: "colour", tokens: "colour" },
    ],
  },
  {
    title: "Layout",
    rows: [
      { property: "Padding", css: "padding", label: "Padding", computed: "padding", kind: "length", tokens: /^--(space|gap|pad)/ },
      { property: "Margin", css: "margin", label: "Margin", computed: "margin", kind: "length", tokens: /^--(space|gap|pad)/ },
      { property: "Gap", css: "gap", label: "Gap", computed: "gap", kind: "length", tokens: /^--(space|gap|pad)/ },
    ],
  },
  {
    title: "Corners",
    rows: [
      { property: "BorderRadius", css: "border-radius", label: "Radius", computed: "border_radius", kind: "length", tokens: /^--(radius|corner)/ },
    ],
  },
];

/** The design's custom properties that fit `row`, in the design's order. */
export function tokensFor(row: PanelProperty, tokens: readonly CustomProperty[]): CustomProperty[] {
  const fits = row.tokens;
  return tokens.filter((token) => (fits === "colour" ? token.kind === "Colour" : fits.test(token.name)));
}

/** A token declared where no own change can write it (REQ-180.7): offered read only. */
export function writable(token: CustomProperty): boolean {
  return !(typeof token.source === "object" && "Outside" in token.source);
}

export const outsideReason = "Defined outside this specification";

/** The value every element has, or `mixed` when they differ; `null` without elements. */
export function sharedValue(values: readonly string[]): { mixed: false; value: string } | { mixed: true } | null {
  const first = values[0];
  if (first === undefined) return null;
  return values.every((value) => value === first) ? { mixed: false, value: first } : { mixed: true };
}

/** `#rrggbb` for a CSS colour the frame computed (`rgb()`, `rgba()` or hex), or `null` for another notation. */
export function hexOf(colour: string): string | null {
  const value = colour.trim().toLowerCase();
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(value);
  if (hex !== null) {
    const digits = hex[1] ?? "";
    return digits.length === 3 ? `#${digits.replace(/./g, "$&$&")}` : value;
  }
  const rgb = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)(?:[\s,/]+([\d.]+%?))?\s*\)$/.exec(value);
  if (rgb === null) return null;
  return `#${[rgb[1], rgb[2], rgb[3]].map((part) => Number(part).toString(16).padStart(2, "0")).join("")}`;
}

/**
 * A computed value as a row shows it: colours as `#rrggbb` where they can be, and fractions of a pixel
 * cut to two decimals (`13.3333px` → `13.33px`).
 */
export function shownValue(kind: ValueKind, value: string): string {
  if (kind === "colour") return hexOf(value) ?? value;
  return value.replace(/(\d+\.\d{2})\d+/g, "$1");
}

/** Whether `colour` is fully transparent, as an unset background computes. */
export function transparent(colour: string): boolean {
  const value = colour.replaceAll(" ", "").toLowerCase();
  return value === "transparent" || /^rgba\(\d+,\d+,\d+,0\)$/.test(value);
}

/** The token whose declared value is `value` (colours compared as hex), or `null`. */
export function tokenMatching(value: string, tokens: readonly CustomProperty[]): CustomProperty | null {
  const hex = hexOf(value);
  return (
    tokens.find((token) => token.value.trim() === value.trim() || (hex !== null && hexOf(token.value) === hex)) ?? null
  );
}

/**
 * `value` with its single number moved by `step` (ArrowUp and ArrowDown in a length field), keeping
 * its unit; `null` when it is not one number with an optional unit.
 */
export function stepped(value: string, step: number): string | null {
  const length = /^(-?\d*\.?\d+)([a-z%]*)$/i.exec(value.trim());
  if (length === null) return null;
  const next = Math.round((Number(length[1]) + step) * 100) / 100;
  return `${String(next)}${length[2] ?? ""}`;
}

/**
 * A typed font family as a CSS value: a family name with spaces is quoted with `'`, which the core
 * writes inside the `style` attribute's double quotes (design §25); a list or a quoted name is kept.
 */
export function familyValue(typed: string): string {
  const family = typed.trim();
  return /\s/.test(family) && !/[,'"]/.test(family) ? `'${family}'` : family;
}

/** The generic families every font field offers last (REQ-180.2). */
export const genericFamilies: readonly string[] = ["system-ui", "sans-serif", "serif", "monospace", "cursive"];

/** The weights a weight field offers. */
export const weights: readonly string[] = ["100", "200", "300", "400", "500", "600", "700", "800", "900"];
