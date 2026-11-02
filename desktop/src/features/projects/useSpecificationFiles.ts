import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { documentInventory } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import type { DocumentListing } from "./treeModel";

type SpecificationFiles = DocumentListing["documents"];

function splitIds(ids: string): string[] {
  return ids === "" ? [] : ids.split("\n");
}

/**
 * The files of the given specifications (the active one and those the navigator's Files view has
 * expanded), from the core's inventory (document_inventory), by specification id. The one owner of
 * listing a specification's files in the navigator. A specification is listed when it first
 * appears in `specificationIds`, and again when its documents change, the catalog is stale or the
 * extensions change; one not listed yet is absent. A listing stays while it is listed again. A
 * specification that leaves `specificationIds` is not returned and not kept current, but its last
 * listing is kept, so expanding it again shows its files at once while they are listed again.
 */
export function useSpecificationFiles(
  specificationIds: readonly string[],
): ReadonlyMap<string, SpecificationFiles> {
  const { cache } = useWorkbenchData();
  const [files, setFiles] = useState<ReadonlyMap<string, SpecificationFiles>>(new Map());
  // The latest request per wanted specification: a result of an older request, or of a
  // specification that left, is ignored.
  const requests = useRef(new Map<string, number>());
  const requested = useRef(0);
  // The ids as one value, so a new array with the same ids does not list them again.
  const ids = specificationIds.join("\n");

  const list = useCallback((id: string) => {
    requested.current += 1;
    const request = requested.current;
    requests.current.set(id, request);
    const listed = (value: SpecificationFiles) => {
      if (requests.current.get(id) !== request) return;
      setFiles((all) => new Map(all).set(id, value));
    };
    documentInventory(id).then(
      (inventory) => {
        listed({ kind: "loaded", entries: inventory.entries, warnings: inventory.warnings });
      },
      (error: unknown) => {
        listed({ kind: "failed", message: describeFailure(error) });
      },
    );
  }, []);

  // Lists the specifications that are new and stops following those that left.
  useEffect(() => {
    const wanted = new Set(splitIds(ids));
    for (const id of [...requests.current.keys()]) {
      if (!wanted.has(id)) requests.current.delete(id);
    }
    wanted.forEach((id) => {
      if (!requests.current.has(id)) list(id);
    });
  }, [ids, list]);
  useEffect(() => {
    const pending = requests.current;
    return () => {
      pending.clear();
    };
  }, []);

  useEffect(() => {
    const all = splitIds(ids);
    const listAll = () => {
      all.forEach(list);
    };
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
      unsubscribes.forEach((unsubscribe) => {
        unsubscribe();
      });
    };
  }, [cache, ids, list]);
  return useMemo(() => {
    const wanted = new Set(splitIds(ids));
    return new Map([...files].filter(([id]) => wanted.has(id)));
  }, [files, ids]);
}
