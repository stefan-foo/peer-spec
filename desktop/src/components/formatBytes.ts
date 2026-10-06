const units = ["KB", "MB", "GB", "TB"] as const;

/** A no-break space keeps a number with its unit when the line wraps. */
const unitSpace = " ";

const wholeNumber = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
const oneDecimal = new Intl.NumberFormat(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/**
 * A file size the way the native app shows it in Storage settings and document tooltips (decimal
 * units, as Finder does): whole bytes below 1 KB, whole KB, then one decimal from MB. Numbers
 * follow the user's locale, and a no-break space separates the number from its unit.
 */
export function formatBytes(bytes: number): string {
  if (bytes < 1000) {
    return bytes === 1 ? `1${unitSpace}byte` : `${wholeNumber.format(bytes)}${unitSpace}bytes`;
  }
  let value = bytes / 1000;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const text = unit === 0 ? wholeNumber.format(value) : oneDecimal.format(value);
  return `${text}${unitSpace}${units[unit] ?? "TB"}`;
}
