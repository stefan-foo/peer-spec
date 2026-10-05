const units = ["KB", "MB", "GB", "TB"] as const;

/**
 * A file size the way the native app shows it in Storage settings and document tooltips (decimal
 * units, as Finder does): whole bytes below 1 KB, whole KB, then one decimal from MB.
 */
export function formatBytes(bytes: number): string {
  if (bytes < 1000) {
    return bytes === 1 ? "1 byte" : `${String(bytes)} bytes`;
  }
  let value = bytes / 1000;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return unit === 0 ? `${String(Math.round(value))} KB` : `${value.toFixed(1)} ${units[unit] ?? "TB"}`;
}
