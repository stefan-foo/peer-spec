import { useEffect, useState } from "react";

import { type AppearancePreference, darkSchemeQuery, resolveTheme } from "./appearance";

/**
 * Holds the appearance preference and keeps the root element's `data-theme` in step with it and,
 * for the system preference, with the system appearance.
 */
export function useAppearance(): [AppearancePreference, (preference: AppearancePreference) => void] {
  const [preference, setPreference] = useState<AppearancePreference>("system");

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

  return [preference, setPreference];
}
