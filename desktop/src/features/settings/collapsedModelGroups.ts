import { useState } from "react";

import { type CollapsedSet, type CollapsedSetField, useCollapsedSet } from "../../app/useCollapsedSet";
import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import type { PresentationPreferences, ProviderKind } from "../../generated/bindings";

/**
 * The provider groups the person collapsed in the Models table; a newly reported provider starts
 * expanded.
 */
export type CollapsedModelGroups = CollapsedSet<ProviderKind>;

const collapsedModelProviders: CollapsedSetField<ProviderKind> = {
  read: (layout) => layout.collapsed_model_providers,
  write: (collapsed) => ({ collapsed_model_providers: collapsed }),
  noun: "model groups",
};

/**
 * The Models table's collapsed provider groups, kept in the saved presentation preferences
 * (`collapsed_model_providers`) beside the navigator's collapsed projects. `onFailure` receives why
 * a read or a save failed.
 */
export function useCollapsedModelGroups(onFailure: (message: string) => void): CollapsedModelGroups {
  const [preferences, setPreferences] = useState<PresentationPreferences | null>(null);
  usePresentationPreferences(setPreferences, onFailure);
  return useCollapsedSet(collapsedModelProviders, preferences, onFailure);
}
