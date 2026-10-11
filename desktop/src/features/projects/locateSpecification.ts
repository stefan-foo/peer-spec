import type { SpecificationRow } from "../../generated/bindings";
import { chooseProjectFolder, repairSpecification } from "../../ipc/projects";

/**
 * Repair of a specification whose folder moved: the user picks the folder in the native dialog
 * and the core accepts it only when it keeps the specification's recorded filesystem identity
 * (`repair_specification`). Resolves to the repaired row, or `null` when the dialog was cancelled.
 */
export async function locateSpecification(specification: SpecificationRow): Promise<SpecificationRow | null> {
  const chosen = await chooseProjectFolder(`Locate ${specification.title}`);
  return chosen === null ? null : repairSpecification(specification.id, chosen.path);
}
