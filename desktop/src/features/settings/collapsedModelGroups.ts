import { useCallback, useState } from "react";

import type { ProviderKind } from "../../generated/bindings";

/** Where the collapsed provider groups of the Models table are kept in the window's local storage. */
export const collapsedModelGroupsKey = "peerspec.models.collapsedProviders";

function readCollapsed(): ReadonlySet<ProviderKind> {
  const stored = window.localStorage.getItem(collapsedModelGroupsKey);
  if (stored === null) return new Set();
  const parsed: unknown = JSON.parse(stored);
  if (!Array.isArray(parsed) || !parsed.every((entry) => typeof entry === "string")) {
    throw new Error(`The saved collapsed model groups are not a list of provider ids: ${stored}`);
  }
  return new Set(parsed as ProviderKind[]);
}

/** The provider groups the person collapsed in the Models table, and what changes that set. */
export interface CollapsedModelGroups {
  /** The collapsed providers; every other group is expanded, so a newly reported provider starts expanded. */
  collapsed: ReadonlySet<ProviderKind>;
  setCollapsed: (provider: ProviderKind, collapsed: boolean) => void;
}

/**
 * The Models table's collapsed provider groups. They are the person's layout choice on this
 * computer and survive a restart: they live in the web engine's local storage, which the desktop
 * keeps under the data directory (D25), so two data directories never share them. A value that
 * is not a list of provider ids is a typed error, not an empty set.
 */
export function useCollapsedModelGroups(): CollapsedModelGroups {
  const [collapsed, setCollapsedGroups] = useState<ReadonlySet<ProviderKind>>(readCollapsed);
  const setCollapsed = useCallback(
    (provider: ProviderKind, collapse: boolean) => {
      if (collapsed.has(provider) === collapse) return;
      const next = new Set(collapsed);
      if (collapse) next.add(provider);
      else next.delete(provider);
      window.localStorage.setItem(collapsedModelGroupsKey, JSON.stringify([...next]));
      setCollapsedGroups(next);
    },
    [collapsed],
  );
  return { collapsed, setCollapsed };
}
