import type { CSSProperties } from "react";

import { readingColumnWidth } from "../reader/readingPresentation";
import { useReadingPreferences } from "../reader/useReadingPreferences";

/**
 * The style that gives a discussion pane the discussion width chosen in Settings
 * (`--thread-column-width`, which `discussions.css` turns into the side gutter of its parts), or
 * `undefined` until the preferences are read. A discussion with messages and one without share it, so
 * the composer has the same width and edge in both. A failed read is passed to `onFailure` (which
 * should be stable).
 */
export function useThreadColumnStyle(onFailure: (message: string) => void): CSSProperties | undefined {
  const reading = useReadingPreferences(onFailure);
  return reading === null
    ? undefined
    : ({ "--thread-column-width": readingColumnWidth(reading, "discussion") } as CSSProperties);
}
