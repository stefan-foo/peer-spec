import { call } from "./host";

/**
 * `last_selected_specification`: the specification id this window last showed, or `null` when it
 * showed Home or nothing is saved. The host keeps it per window; whether the id can still be shown
 * is decided against the catalog (`features/home/startSelection.ts`).
 */
export function lastSelectedSpecification(): Promise<string | null> {
  return call("last_selected_specification");
}

/** `save_last_selected_specification`: remembers the specification this window shows now, or Home for `null`. */
export function saveLastSelectedSpecification(specificationId: string | null): Promise<null> {
  return call("save_last_selected_specification", { specification_id: specificationId });
}
