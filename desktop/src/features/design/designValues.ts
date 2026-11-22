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

/** An sRGB colour in the RGB picker's coordinates, retaining opacity independently. */
interface RgbColour {
  rgb: string;
  alpha: number;
  alphaHex?: string;
}

function parseRgb(colour: string): RgbColour | null {
  const value = colour.trim().toLowerCase();
  if (value === "transparent") return { rgb: "#000000", alpha: 0 };
  const hex = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/.exec(value);
  if (hex?.[1]) {
    const digits = hex[1].length <= 4 ? hex[1].replace(/./g, "$&$&") : hex[1];
    const rgb = "#" + digits.slice(0, 6);
    const alphaHex = digits.slice(6);
    return alphaHex ? { rgb, alphaHex, alpha: parseInt(alphaHex, 16) / 255 } : { rgb, alpha: 1 };
  }
  const fn = /^rgba?\(([^()]*)\)$/.exec(value);
  if (!fn?.[1]) return null;
  const parts = fn[1].trim().split(/\s*,\s*|\s*\/\s*|\s+/);
  if (parts.length < 3 || parts.length > 4) return null;
  const component = (part: string, maximum: number) => {
    if (!/^[-+]?(?:\d*\.)?\d+%?$/.test(part)) return NaN;
    const number = Number.parseFloat(part);
    return Math.min(maximum, Math.max(0, part.endsWith("%") ? (number / 100) * maximum : number));
  };
  const channels = parts.slice(0, 3).map((part) => component(part, 255));
  const alpha = component(parts[3] ?? "1", 1);
  if (!channels.every(Number.isFinite) || !Number.isFinite(alpha)) return null;
  const rgb = "#" + channels.map((channel) => Math.round(channel).toString(16).padStart(2, "0")).join("");
  return { rgb, alpha };
}

/** The RGB-only native input's value; free CSS text always retains its alpha. */
export function pickerRgb(colour: string): string {
  return parseRgb(colour)?.rgb ?? "#000000";
}

/** Change only RGB. Hex alpha can be reused byte-for-byte; functional alpha retains its precision. */
export function pickedColour(original: string, picked: string): string {
  const colour = parseRgb(original);
  if (colour?.alpha === 1) return picked;
  if (colour?.alphaHex) return picked + colour.alphaHex;
  const channels = [1, 3, 5].map((start) => parseInt(picked.slice(start, start + 2), 16));
  if (colour) return `rgba(${channels.join(", ")}, ${String(colour.alpha)})`;
  // The browser resolves the alpha of other CSS functions (e.g. a colour mixture) in the design.
  if (original.includes("(")) return `rgb(from ${original} ${channels.join(" ")} / alpha)`;
  return picked;
}

/** Show opaque sRGB as hex and retain the CSS spelling of a translucent colour. */
export function shownValue(kind: ValueKind, value: string): string {
  if (kind === "colour") {
    const colour = parseRgb(value);
    return colour?.alpha === 1 ? colour.rgb : value;
  }
  return value.replace(/(\d+\.\d{2})\d+/g, "$1");
}

/** An unset CSS background computes to transparent black. Its picker adds paint at full opacity. */
export function unpaintedBackground(value: string): boolean {
  const colour = parseRgb(value);
  return colour?.rgb === "#000000" && colour.alpha === 0;
}

/** Prefer an exact token declaration; equivalent sRGB colours must also agree on opacity. */
export function tokenMatching(value: string, tokens: readonly CustomProperty[]): CustomProperty | null {
  const exact = tokens.find((token) => token.value.trim() === value.trim());
  if (exact) return exact;
  const colour = parseRgb(value);
  if (colour === null) return null;
  return (
    tokens.find((token) => {
      const candidate = parseRgb(token.value);
      if (candidate?.rgb !== colour.rgb) return false;
      if (candidate.alpha === colour.alpha) return true;
      if (!colour.alphaHex && !candidate.alphaHex) return false;
      // CSSOM can shorten an 8-bit opacity to a decimal that round-trips to that byte.
      return (
        colour.alpha > 0 && colour.alpha < 1 &&
        candidate.alpha > 0 && candidate.alpha < 1 &&
        Math.round(colour.alpha * 255) === Math.round(candidate.alpha * 255)
      );
    }) ?? null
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
