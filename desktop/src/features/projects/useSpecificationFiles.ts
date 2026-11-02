import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { documentInventory } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import type { DocumentListing } from "./treeModel";

type SpecificationFiles = DocumentListing["documents"];

/**
 * The files of the specifications the navigator's Files view has expanded, from the core's
 * inventory (document_inventory), by specification id. Each is listed when it is first expanded and
 * again when its documents change, the catalog is stale or the extensions change; a specification
 * not listed yet is absent. Listings of specifications collapsed again are kept, so expanding one
 * shows its files at once while they are listed again.
 */
export function useSpecificationFiles(
  specificationIds: readonly string[],
): ReadonlyMap<string, SpecificationFiles> {
  const { cache } = useWorkbenchData();
  const [files, setFiles] = useState<ReadonlyMap<string, SpecificationFiles>>(new Map());
  // The ids as one value, so a new array with the same ids does not list them again.
  const ids = specificationIds.join("\n");
  useEffect(() => {
    if (ids === "") return;
    let current = true;
    const listed = (id: string, value: SpecificationFiles) => {
      if (current) setFiles((all) => new Map(all).set(id, value));
    };
    const list = (id: string) => {
      documentInventory(id).then(
        (inventory) => {
          listed(id, { kind: "loaded", entries: inventory.entries, warnings: inventory.warnings });
        },
        (error: unknown) => {
          listed(id, { kind: "failed", message: describeFailure(error) });
        },
      );
    };
    const all = ids.split("\n");
    const listAll = () => {
      all.forEach(list);
    };
    listAll();
    const unsubscribes = [
      cache.subscribe(entityKeys.catalog, listAll),
      // Turning an extension on or off changes which files it claims: their kind and viewer.
      cache.subscribe(entityKeys.settings("Plugins"), listAll),
      ...all.map((id) =>
        cache.subscribe(entityKeys.documents(id), () => {
          list(id);
        }),
      ),
    ];
    return () => {
      current = false;
      unsubscribes.forEach((unsubscribe) => {
        unsubscribe();
      });
    };
  }, [cache, ids]);
  return files;
}
