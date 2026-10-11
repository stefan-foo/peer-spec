import { useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { type ReadingPreferences, presentationPreferences, readingPreferencesOf } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";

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
  const revision = useSettingsRevision("Presentation");
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    presentationPreferences()
      .then((saved) => {
        if (!current) return;
        lastRead = readingPreferencesOf(saved);
        setReading(lastRead);
      })
      .catch((error: unknown) => {
        onFailure(`The reading preferences could not be read: ${describeFailure(error)}`);
      });
    return () => {
      current = false;
    };
  }, [revision, onFailure]);
  return reading;
}
