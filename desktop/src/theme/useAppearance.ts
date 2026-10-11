import { useCallback, useEffect, useState } from "react";

import { presentationPreferences, updatePresentationPreferences } from "../ipc/catalog";
import { describeFailure, hasHost } from "../ipc/host";
import {
  type AppearancePreference,
  darkSchemeQuery,
  parseAppearancePreference,
  resolveTheme,
} from "./appearance";

/** The appearance preference, its setter and what went wrong reading or saving it. */
export interface AppearanceModel {
  preference: AppearancePreference;
  /** Applies the choice at once and saves it; a failed save is reported in `failure`. */
  setPreference: (preference: AppearancePreference) => void;
  /** Reads the saved appearance again, after another window saved it. */
  reload: () => void;
  /** Why the saved appearance could not be read, was not recognised, or could not be saved. */
  failure: string | null;
}

/**
 * Holds the appearance preference, loaded from the saved presentation preferences, and keeps the
 * root element's `data-theme` in step with it and, for the system preference, with the system
 * appearance. Outside the Tauri host (interface development in a browser) nothing is loaded or
 * saved. The preference is read once `read` is true (the store is open). `loaded` turns true once
 * it was read (or failed to read), so the startup gate can apply it before the first screen.
 */
export function useAppearance(read = true): AppearanceModel & { loaded: boolean } {
  const [preference, setLocalPreference] = useState<AppearancePreference>("system");
  const [failure, setFailure] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(!hasHost());
  const [reads, setReads] = useState(0);

  useEffect(() => {
    if (!read || !hasHost()) {
      return;
    }
    let current = true;
    presentationPreferences()
      .then((saved) => {
        if (!current) {
          return;
        }
        const parsed = parseAppearancePreference(saved.appearance);
        if (parsed === undefined) {
          setFailure(`The saved appearance "${saved.appearance}" is not recognised.`);
        } else {
          setLocalPreference(parsed);
        }
      })
      .catch((error: unknown) => {
        if (current) {
          setFailure(describeFailure(error));
        }
      })
      .finally(() => {
        if (current) {
          setLoaded(true);
        }
      });
    return () => {
      current = false;
    };
  }, [read, reads]);

  useEffect(() => {
    const query = window.matchMedia(darkSchemeQuery);
    const apply = (): void => {
      document.documentElement.dataset["theme"] = resolveTheme(preference, query.matches);
    };
    apply();
    query.addEventListener("change", apply);
    return () => {
      query.removeEventListener("change", apply);
    };
  }, [preference]);

  const setPreference = useCallback((next: AppearancePreference) => {
    setLocalPreference(next);
    setFailure(null);
    if (hasHost()) {
      updatePresentationPreferences((saved) => ({ ...saved, appearance: next })).catch((error: unknown) => {
        setFailure(describeFailure(error));
      });
    }
  }, []);

  const reload = useCallback(() => {
    setReads((count) => count + 1);
  }, []);

  return { preference, setPreference, reload, loaded, failure };
}
