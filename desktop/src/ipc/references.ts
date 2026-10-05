import type { ReferenceTarget } from "../generated/bindings";
import { call } from "./host";

/**
 * `open_reference`: resolves a clicked file citation (`path:line` or `path#Lline`) in the
 * discussion's specification. The host reveals a launcher in the file manager and opens a
 * repository text file with the system default application; a `Specification` target is returned
 * unopened, for the reader to show.
 */
export function openReference(specificationId: string, reference: string): Promise<ReferenceTarget> {
  return call("open_reference", { specification_id: specificationId, reference });
}
