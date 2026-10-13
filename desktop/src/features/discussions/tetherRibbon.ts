/** A rectangle by its edges, in the overlay's coordinates. */
export interface Edges {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Where the tether's ends are, in the overlay's coordinates. */
export interface RibbonEnds {
  /** The open discussion's pin. */
  pin: Edges;
  /** The visible part of the reader: a pin outside it leaves from its top or bottom edge. */
  reader: Edges;
  /** The right edge of the reading column, where such a sliver starts. */
  columnRight: number;
  /** The quoted passage in the panel. */
  quote: Edges;
  /** The visible part of the panel; the ribbon meets only the visible part of the quote. */
  panel: Edges;
}

/** The ribbon to draw: SVG path data for its band and its two rims. */
export interface Ribbon {
  band: string;
  upperRim: string;
  lowerRim: string;
  /** Where the gradient runs from and to. */
  x1: number;
  x2: number;
  /** The pin is scrolled out of the reader: the ribbon is a sliver from the reader's edge. */
  edge: boolean;
  /** The pin's centre and the radius around it the ribbon leaves clear (the pin and its ring); null for a sliver. */
  pinClearance: { x: number; y: number; radius: number } | null;
}

/** The height of the sliver from the reader's edge while the pin is scrolled out of view. */
const sliverHeight = 3;
/** The ribbon leaves the pin this far inside its right edge, under the pin. */
const pinOverlap = 3;
/** The ring the open pin draws around itself (reader.css: 2 px gap and 1.5 px ring). */
const pinRing = 3.5;
/** The ribbon ends this far before the quote's left edge. */
const quoteGap = 2;
/** The least horizontal reach of the curves' control points. */
const minimumControl = 24;
/** A sliver starts this far right of the reading column. */
const columnGap = 4;

function format(value: number): string {
  return String(Math.round(value * 100) / 100);
}

/**
 * The ribbon from the open discussion's pin to its quoted passage, or `null` when there is none to
 * draw: the pin is outside the reader horizontally (in a horizontally scrolled frame), the quote is
 * not visible in the panel, or the quote is not to the right of the pin's start.
 *
 * The ribbon leaves the right side of the pin at the pin's height (inset 1 px) and widens with
 * two cubic Béziers with horizontal tangents to the visible height of the quote at its left edge.
 * A pin scrolled above or below the reader is replaced by a 3 px sliver at that edge of the
 * reader, at the reading column's right edge; a pin partly out of view is cut at the reader's edge.
 */
export function ribbonGeometry({ pin, reader, columnRight, quote, panel }: RibbonEnds): Ribbon | null {
  const pinCentre = (pin.left + pin.right) / 2;
  if (pinCentre < reader.left || pinCentre > reader.right) return null;
  const quoteTop = Math.max(quote.top, panel.top);
  const quoteBottom = Math.min(quote.bottom, panel.bottom);
  if (quoteBottom - quoteTop < 1 || quote.left < panel.left || quote.left > panel.right) return null;
  const above = pin.bottom <= reader.top;
  const below = pin.top >= reader.bottom;
  const edge = above || below;
  const x1 = edge ? Math.min(columnRight + columnGap, reader.right) : pin.right - pinOverlap;
  const x2 = quote.left - quoteGap;
  if (x2 <= x1) return null;
  let top: number;
  let bottom: number;
  if (above) {
    top = reader.top;
    bottom = reader.top + sliverHeight;
  } else if (below) {
    top = reader.bottom - sliverHeight;
    bottom = reader.bottom;
  } else {
    top = Math.max(pin.top + 1, reader.top);
    bottom = Math.min(pin.bottom - 1, reader.bottom);
  }
  const control = Math.max(minimumControl, (x2 - x1) / 2);
  const upperRim = `M${format(x1)},${format(top)} C${format(x1 + control)},${format(top)} ${format(x2 - control)},${format(quoteTop)} ${format(x2)},${format(quoteTop)}`;
  const lowerRim = `M${format(x1)},${format(bottom)} C${format(x1 + control)},${format(bottom)} ${format(x2 - control)},${format(quoteBottom)} ${format(x2)},${format(quoteBottom)}`;
  const band = `${upperRim} L${format(x2)},${format(quoteBottom)} C${format(x2 - control)},${format(quoteBottom)} ${format(x1 + control)},${format(bottom)} ${format(x1)},${format(bottom)} Z`;
  return {
    band,
    upperRim,
    lowerRim,
    x1,
    x2,
    edge,
    pinClearance: edge
      ? null
      : {
          x: pinCentre,
          y: (pin.top + pin.bottom) / 2,
          radius: (pin.right - pin.left) / 2 + pinRing,
        },
  };
}
