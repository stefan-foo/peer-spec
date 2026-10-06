import { useEffect, useMemo, useSyncExternalStore } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { RecoveryBlocker } from "../../generated/bindings";
import { type RecoveryPlacement, isPlacedIn } from "./recoveryModel";
import { type RecoveryBlockers, type RecoveryView, recoveryStoreFor } from "./recoveryStore";

/** The window's blockers and the store that acts on them; see {@link RecoveryBlockers}. */
export interface RecoveryState extends RecoveryView {
  recovery: RecoveryBlockers;
}

/** Follows this window's recovery blockers once the change feed is ready. */
export function useRecovery(): RecoveryState {
  const { cache, ready } = useWorkbenchData();
  const recovery = recoveryStoreFor(cache);
  const view = useSyncExternalStore(recovery.subscribe, recovery.getSnapshot);
  useEffect(() => {
    if (!ready) return;
    return recovery.attach();
  }, [ready, recovery]);
  return { ...view, recovery };
}

const none: readonly RecoveryBlocker[] = [];

/** The blockers of one specification, project or discussion (`null` for none). */
export function useRecoveryBlockers(placement: RecoveryPlacement | null): {
  state: RecoveryState;
  blockers: readonly RecoveryBlocker[];
} {
  const state = useRecovery();
  const kind = placement?.kind;
  const id = placement?.id;
  const blockers = useMemo(() => {
    if (kind === undefined || id === undefined || state.blockers === null) return none;
    const placed = state.blockers.filter((blocker) => isPlacedIn(blocker, { kind, id }));
    return placed.length === 0 ? none : placed;
  }, [state.blockers, kind, id]);
  return { state, blockers };
}
