import { useCallback, useMemo, useState } from "react";

import type { PresentationPreferences } from "../../generated/bindings";
import { layoutPreferencesOf, updateLayoutPreferences } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";

/** The projects the person collapsed in the navigator, and what changes that set. */
export interface CollapsedProjects {
  /** The saved collapsed project ids; every other project is expanded. */
  collapsed: ReadonlySet<string>;
  /** Collapses or expands one project as the person's choice, and saves it. */
  setCollapsed: (projectId: string, collapsed: boolean) => void;
  /** Collapses exactly `projectIds` (or expands them all with `false`), and saves it. */
  setAllCollapsed: (projectIds: readonly string[], collapsed: boolean) => void;
}

/**
 * The navigator's collapsed projects (REQ-087.5, D15), kept in the saved presentation preferences
 * (`collapsed_projects`) so they survive a restart. `preferences` is the latest read of them; a
 * choice shows at once and is saved against the values saved at that moment. Only the person's
 * own toggles save: a project shown for the selected specification is not a choice (the sidebar
 * keeps that apart). `onFailure` receives why a save failed.
 */
export function useCollapsedProjects(
  preferences: PresentationPreferences | null,
  onFailure: (message: string) => void,
): CollapsedProjects {
  const saved = useMemo(
    () => (preferences === null ? null : layoutPreferencesOf(preferences).collapsed_projects),
    [preferences],
  );
  const [collapsed, setCollapsedIds] = useState<ReadonlySet<string>>(new Set());
  // Follows each newer read of the saved preferences (adjusted while rendering, not in an effect).
  const [synced, setSynced] = useState<readonly string[] | null>(null);
  if (saved !== null && saved !== synced) {
    setSynced(saved);
    setCollapsedIds(new Set(saved));
  }

  const save = useCallback(
    (next: ReadonlySet<string>) => {
      setCollapsedIds(next);
      updateLayoutPreferences({ collapsed_projects: [...next] }).catch((error: unknown) => {
        onFailure(`The collapsed projects could not be saved: ${describeFailure(error)}`);
      });
    },
    [onFailure],
  );
  const setCollapsed = useCallback(
    (projectId: string, collapse: boolean) => {
      if (collapsed.has(projectId) === collapse) return;
      const next = new Set(collapsed);
      if (collapse) next.add(projectId);
      else next.delete(projectId);
      save(next);
    },
    [collapsed, save],
  );
  const setAllCollapsed = useCallback(
    (projectIds: readonly string[], collapse: boolean) => {
      const next = new Set(collapsed);
      for (const id of projectIds) {
        if (collapse) next.add(id);
        else next.delete(id);
      }
      save(next);
    },
    [collapsed, save],
  );
  return { collapsed, setCollapsed, setAllCollapsed };
}
