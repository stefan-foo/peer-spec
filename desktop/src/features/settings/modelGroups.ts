import type {
  ModelRef,
  ModelVisibility,
  ModelVisibilityRow,
  ProviderKind,
  ProviderStatus,
} from "../../generated/bindings";
import { providerNames } from "./providerState";

/** The providers that lead the Models page, in this order; every other provider follows by name. */
const leadingProviders: readonly ProviderKind[] = ["codex", "claude"];

/** The stable order of provider groups (SPEC-021 REQ-136.1): Codex, Claude Code, then others by name. */
export function compareProviders(first: ProviderKind, second: ProviderKind): number {
  const rank = (provider: ProviderKind): number => {
    const index = leadingProviders.indexOf(provider);
    return index === -1 ? leadingProviders.length : index;
  };
  return rank(first) - rank(second) || providerNames[first].localeCompare(providerNames[second]);
}

/** One provider's part of the Models table. */
export interface ModelGroup {
  provider: ProviderKind;
  /** The provider's status when the core reported one; models can outlive a status that is not ready. */
  status: ProviderStatus | undefined;
  /** The provider's model rows in the core's order; empty when it offers none. */
  rows: ModelVisibilityRow[];
  /** How many of `rows` the pickers show. */
  shown: number;
}

/**
 * The groups of the Models table: every provider that has model rows or a reported status, in
 * {@link compareProviders} order. A provider that is off or not ready has no rows and keeps its
 * group, so the page can say why.
 */
export function modelGroups(
  rows: readonly ModelVisibilityRow[],
  statuses: readonly ProviderStatus[],
): ModelGroup[] {
  const providers = new Set<ProviderKind>([
    ...rows.map((row) => row.model.provider),
    ...statuses.map((status) => status.provider),
  ]);
  return [...providers].sort(compareProviders).map((provider) => {
    const own = rows.filter((row) => row.model.provider === provider);
    return {
      provider,
      status: statuses.find((status) => status.provider === provider),
      rows: own,
      shown: own.filter((row) => row.shown).length,
    };
  });
}

function sameModel(first: ModelRef, second: ModelRef): boolean {
  return first.provider === second.provider && first.model_id === second.model_id;
}

/**
 * The saved visibility after showing or hiding every model of `provider`, for one atomic
 * `save_model_visibility`. Levels stay as saved, and saved models the latest discovery does not
 * list stay in the list. The core owns the invariants: it refuses a list with nothing shown and
 * repairs defaults that become hidden.
 *
 * Exactly the discovered models shown is saved as the absent list, the form that also offers
 * models discovered later (what the per-model toggle does).
 */
export function visibilityWithProviderShown(
  saved: ModelVisibility,
  rows: readonly ModelVisibilityRow[],
  provider: ProviderKind,
  shown: boolean,
): ModelVisibility {
  const refOf = (row: ModelVisibilityRow): ModelRef => ({
    provider: row.model.provider,
    model_id: row.model.id,
  });
  const discovered = rows.map(refOf);
  const own = rows.filter((row) => row.model.provider === provider).map(refOf);
  const current = saved.shown_models ?? discovered;
  const next = shown
    ? [...current, ...own.filter((ref) => !current.some((entry) => sameModel(entry, ref)))]
    : current.filter((entry) => !own.some((ref) => sameModel(entry, ref)));
  const exactlyDiscovered =
    next.length === discovered.length &&
    discovered.every((ref) => next.some((entry) => sameModel(entry, ref)));
  return { ...saved, shown_models: exactlyDiscovered ? null : next };
}
