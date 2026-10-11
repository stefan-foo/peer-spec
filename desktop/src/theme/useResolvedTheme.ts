import { useSyncExternalStore } from "react";

import type { Theme } from "./appearance";

function subscribe(onChange: () => void): () => void {
  // `useAppearance` writes the resolved theme to the root's data-theme; follow it.
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => {
    observer.disconnect();
  };
}

function snapshot(): Theme {
  return document.documentElement.dataset["theme"] === "dark" ? "dark" : "light";
}

/**
 * The theme in effect (light or dark), as `useAppearance` resolved it from the preference and the
 * system. For views that cannot read the page's CSS variables, such as the content frame.
 */
export function useResolvedTheme(): Theme {
  return useSyncExternalStore(subscribe, snapshot);
}
