import type { ReferenceTarget } from "../generated/bindings";
import { specificationOwner } from "./composer";
import { call } from "./host";

/**
 * `open_reference`: resolves a clicked file citation (`path:line` or `path#Lline`) in the
 * discussion's specification. The host reveals a launcher in the file manager and opens a
 * repository text file with the system default application; a `Specification` target is returned
 * unopened, for the reader to show.
 */
export function openReference(specificationId: string, reference: string): Promise<ReferenceTarget> {
  return call("open_reference", { owner: specificationOwner(specificationId), reference });
}

/** Explicitly opens or reveals the shown inventory document through the core's T1.26 policy. */
export function openDocumentExternally(
  specificationId: string,
  relativePath: string,
  reveal: boolean,
): Promise<ReferenceTarget> {
  return call("open_document_externally", {
    specification_id: specificationId,
    relative_path: relativePath,
    reveal,
  });
}
