import { useEffect, useState } from "react";

import type { DocumentEntry } from "../generated/bindings";
import { documentInventory } from "../ipc/documents";
import { describeFailure } from "../ipc/host";
import { entityKeys } from "./entityCache";
import { useEntityRevision } from "./useEntityRevision";

/** A specification's documents as the title bar's file strip knows them. */
export type SpecificationDocuments =
  | { kind: "loading" }
  // `entries` are in the core's inventory order.
  | { kind: "loaded"; entries: DocumentEntry[] }
  | { kind: "failed"; message: string };

interface Reading {
  specificationId: string;
  documents: SpecificationDocuments;
}

/**
 * The documents of `specificationId` from the core's inventory (`document_inventory`), read again
 * whenever the catalog, that specification's documents or the extensions change on the change
 * feed. The previous
 * list stays while it reloads, and a list of another specification is never shown for this one.
 * With no specification (`null`) nothing is read and the result stays "loading".
 */
export function useSpecificationDocuments(specificationId: string | null): SpecificationDocuments {
  const revision = useEntityRevision(
    entityKeys.catalog,
    entityKeys.documents(specificationId ?? ""),
    entityKeys.settings("Plugins"),
  );
  const [reading, setReading] = useState<Reading | null>(null);
  useEffect(() => {
    if (specificationId === null) return;
    let current = true;
    documentInventory(specificationId).then(
      (inventory) => {
        if (current) {
          setReading({ specificationId, documents: { kind: "loaded", entries: inventory.entries } });
        }
      },
      (error: unknown) => {
        if (current) {
          setReading({ specificationId, documents: { kind: "failed", message: describeFailure(error) } });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [specificationId, revision]);
  return reading?.specificationId === specificationId ? reading.documents : { kind: "loading" };
}
