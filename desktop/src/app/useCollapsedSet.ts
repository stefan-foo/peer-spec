import { useCallback, useMemo, useState } from "react";

import type { PresentationPreferences } from "../generated/bindings";
import { type LayoutPreferences, layoutPreferencesOf, updateLayoutPreferences } from "../ipc/catalog";
import { describeFailure } from "../ipc/host";

/** One collapsible set kept in the saved layout preferences: where it is read, written and named. */
export interface CollapsedSetField<K extends string> {
  read: (layout: LayoutPreferences) => readonly K[];
  write: (collapsed: K[]) => Partial<LayoutPreferences>;
  /** What the set holds, for the message of a failed save ("projects"). */
  noun: string;
}

/** A set of collapsed items, and what changes it. */
export interface CollapsedSet<K extends string> {
  /** The saved collapsed items; every other item is expanded. */
  collapsed: ReadonlySet<K>;
  /** Collapses or expands one item as the person's choice, and saves it. */
  setCollapsed: (item: K, collapsed: boolean) => void;
  /** Collapses exactly `items` (or expands them all with `false`), and saves it. */
  setAllCollapsed: (items: readonly K[], collapsed: boolean) => void;
}

/**
 * The items the person collapsed (the navigator's projects, the Models table's provider groups),
 * kept in the saved presentation preferences so they survive a restart and follow a save from
 * another window. `preferences` is the latest read of them; a choice shows at once and is saved
 * against the values saved at that moment. `onFailure` receives why a save failed.
 */
export function useCollapsedSet<K extends string>(
  field: CollapsedSetField<K>,
  preferences: PresentationPreferences | null,
  onFailure: (message: string) => void,
): CollapsedSet<K> {
  const saved = useMemo(
    () => (preferences === null ? null : field.read(layoutPreferencesOf(preferences))),
    [field, preferences],
  );
  const [collapsed, setCollapsedItems] = useState<ReadonlySet<K>>(new Set());
  // Follows each newer read of the saved preferences (adjusted while rendering, not in an effect).
  const [synced, setSynced] = useState<readonly K[] | null>(null);
  if (saved !== null && saved !== synced) {
    setSynced(saved);
    setCollapsedItems(new Set(saved));
  }

  const save = useCallback(
    (next: ReadonlySet<K>) => {
      setCollapsedItems(next);
      updateLayoutPreferences(field.write([...next])).catch((error: unknown) => {
        onFailure(`The collapsed ${field.noun} could not be saved: ${describeFailure(error)}`);
      });
    },
    [field, onFailure],
  );
  const setCollapsed = useCallback(
    (item: K, collapse: boolean) => {
      if (collapsed.has(item) === collapse) return;
      const next = new Set(collapsed);
      if (collapse) next.add(item);
      else next.delete(item);
      save(next);
    },
    [collapsed, save],
  );
  const setAllCollapsed = useCallback(
    (items: readonly K[], collapse: boolean) => {
      const next = new Set(collapsed);
      for (const item of items) {
        if (collapse) next.add(item);
        else next.delete(item);
      }
      save(next);
    },
    [collapsed, save],
  );
  return { collapsed, setCollapsed, setAllCollapsed };
}
