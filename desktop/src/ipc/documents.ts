import type {
  DocumentEntry,
  DocumentInventory,
  DocumentSnapshot,
  ImageDocument,
} from "../generated/bindings";
import { call } from "./host";

/** `list_documents`: the files of a specification's inventory, in the core's order. */
export function listDocuments(specificationId: string): Promise<DocumentEntry[]> {
  return call("list_documents", { specification_id: specificationId });
}

/** `document_inventory`: the inventory's files and a warning naming each entry it skipped. */
export function documentInventory(specificationId: string): Promise<DocumentInventory> {
  return call("document_inventory", { specification_id: specificationId });
}

/** `read_document`: a saved document rendered by the core, with its revision and source map. */
export function readDocument(specificationId: string, relativePath: string): Promise<DocumentSnapshot> {
  return call("read_document", { specification_id: specificationId, relative_path: relativePath });
}

/** `describe_image`: the revision of a saved image document, which names it in the asset protocol. */
export function describeImage(specificationId: string, relativePath: string): Promise<ImageDocument> {
  return call("describe_image", { specification_id: specificationId, relative_path: relativePath });
}
