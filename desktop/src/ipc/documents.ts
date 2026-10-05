import type { DocumentEntry, DocumentSnapshot } from "../generated/bindings";
import { call } from "./host";

/** `list_documents`: the files of a specification's inventory, in the core's order. */
export function listDocuments(specificationId: string): Promise<DocumentEntry[]> {
  return call("list_documents", { specification_id: specificationId });
}

/** `read_document`: a saved document rendered by the core, with its revision and source map. */
export function readDocument(specificationId: string, relativePath: string): Promise<DocumentSnapshot> {
  return call("read_document", { specification_id: specificationId, relative_path: relativePath });
}
