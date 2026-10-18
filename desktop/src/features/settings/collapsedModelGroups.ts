import { useCallback, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import type { ProviderKind } from "../../generated/bindings";
import { layoutPreferencesOf, updateLayoutPreferences } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";

/** The provider groups the person collapsed in the Models table, and what changes that set. */
export interface CollapsedModelGroups {
  /** The collapsed providers; every other group is expanded, so a newly reported provider starts expanded. */
  collapsed: ReadonlySet<ProviderKind>;
  /** Collapses or expands one provider's group as the person's choice, and saves it. */
  setCollapsed: (provider: ProviderKind, collapsed: boolean) => void;
}

/**
 * The Models table's collapsed provider groups, kept in the saved presentation preferences
 * (`collapsed_model_providers`) beside the navigator's collapsed projects, so they survive a
 * restart and follow a save from another window. A choice shows at once and is saved against the
 * values saved at that moment. `onFailure` receives why a read or a save failed.
 */
export function useCollapsedModelGroups(onFailure: (message: string) => void): CollapsedModelGroups {
  const [collapsed, setCollapsedGroups] = useState<ReadonlySet<ProviderKind>>(new Set());
  usePresentationPreferences((saved) => {
    setCollapsedGroups(new Set(layoutPreferencesOf(saved).collapsed_model_providers));
  }, onFailure);
  const setCollapsed = useCallback(
    (provider: ProviderKind, collapse: boolean) => {
      if (collapsed.has(provider) === collapse) return;
      const next = new Set(collapsed);
      if (collapse) next.add(provider);
      else next.delete(provider);
      setCollapsedGroups(next);
      updateLayoutPreferences({ collapsed_model_providers: [...next] }).catch((error: unknown) => {
        onFailure(`The collapsed model groups could not be saved: ${describeFailure(error)}`);
      });
    },
    [collapsed, onFailure],
  );
  return { collapsed, setCollapsed };
}
