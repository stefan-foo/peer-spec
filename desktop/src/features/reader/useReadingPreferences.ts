import { useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { type ReadingPreferences, readingPreferencesOf } from "../../ipc/catalog";

/** The preferences last read in this window, so a surface opened later starts with them. */
let lastRead: ReadingPreferences | null = null;

/**
 * The saved reading preferences (font, size, line width, line spacing), `null` until the first read
 * and while there is no host. They are read again whenever the presentation preferences change, in
 * this window or another. A failed read keeps the last value read and is passed to `onFailure`
 * (which should be stable) rather than hidden.
 */
export function useReadingPreferences(onFailure: (message: string) => void): ReadingPreferences | null {
  const [reading, setReading] = useState<ReadingPreferences | null>(lastRead);
  usePresentationPreferences(
    (saved) => {
      lastRead = readingPreferencesOf(saved);
      setReading(lastRead);
    },
    (description) => {
      onFailure(`The reading preferences could not be read: ${description}`);
    },
  );
  return reading;
}
