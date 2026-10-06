import { useEffect, useSyncExternalStore } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import { type EditingView, type SpecificationEditing, editingStoreFor, noEditing } from "./editingStore";

const nothing = (): (() => void) => () => undefined;

/** A specification's editing activity and the actions on it; see {@link SpecificationEditing}. */
export interface EditingState extends EditingView {
  /** The shared model whose commands act on the specification; `null` while none is selected. */
  actions: SpecificationEditing | null;
}

/**
 * Follows the specification's editing activity (`null` for none) once the change feed is ready:
 * the snapshot arrives from the core and is read again on `EditingChanged`, so every view of the
 * same specification in this window shows one state without polling.
 */
export function useSpecificationEditing(specificationId: string | null): EditingState {
  const { cache, ready } = useWorkbenchData();
  const model = specificationId === null ? null : editingStoreFor(cache).of(specificationId);
  const view = useSyncExternalStore(model?.subscribe ?? nothing, model?.getSnapshot ?? (() => noEditing));
  useEffect(() => {
    if (!ready || model === null) return;
    return model.attach();
  }, [ready, model]);
  return { ...view, actions: model };
}
