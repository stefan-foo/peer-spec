import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { CatalogPresentation, CatalogSort } from "../../generated/bindings";
import { catalogView } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";

/** Any order: only membership of the complete catalog is read. */
const anyOrder: CatalogSort = {
  projects: "LastUpdate",
  specifications: "LastUpdate",
  manual_project_order: [],
};

function registers(catalog: CatalogPresentation, specificationId: string): boolean {
  const rows = [
    ...catalog.projects.flatMap((project) => project.specifications),
    ...catalog.standalone_specs,
    ...catalog.archived,
  ];
  return rows.some((row) => row.id === specificationId);
}

/** Whether the catalog still holds a specification, and why that could not be read. */
export interface SpecificationRegistration {
  /** `false` once the catalog no longer holds the specification (its project was closed); `null` until read. */
  registered: boolean | null;
  failure: string | null;
}

/**
 * Whether `specificationId` is still in the complete catalog (every registered specification,
 * whether or not its source is available or the sidebar shows it), read again whenever the change
 * feed reports a catalog change. Closing a project removes its specifications from the catalog,
 * which is what a window of one of its discussions waits for.
 */
export function useSpecificationRegistered(specificationId: string): SpecificationRegistration {
  const { cache, ready } = useWorkbenchData();
  const [reloads, setReloads] = useState(0);
  const [state, setState] = useState<SpecificationRegistration>({ registered: null, failure: null });

  useEffect(
    () =>
      cache.subscribe(entityKeys.catalog, () => {
        setReloads((count) => count + 1);
      }),
    [cache],
  );

  useEffect(() => {
    if (!ready) return;
    let current = true;
    catalogView(anyOrder, "", "Complete").then(
      (catalog) => {
        if (current) setState({ registered: registers(catalog, specificationId), failure: null });
      },
      (error: unknown) => {
        if (current) setState((previous) => ({ ...previous, failure: describeFailure(error) }));
      },
    );
    return () => {
      current = false;
    };
  }, [ready, specificationId, reloads]);

  return state;
}
