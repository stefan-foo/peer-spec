import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  CatalogPresentation,
  PresentationPreferences,
  ProjectSort,
  SpecificationSort,
} from "../../generated/bindings";
import {
  catalogView,
  movedManualOrder,
  presentationPreferences,
  updatePresentationPreferences,
} from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";
import { catalogSortFrom, withProjectSort, withSpecificationSort } from "./catalogSort";

/** How long a search waits for further typing before it asks the core. */
const SEARCH_DELAY_MS = 100;

/** The sidebar's catalog: saved orders, the presentation the core computed, and their failures. */
export interface CatalogModel {
  preferences: PresentationPreferences | null;
  /** Why the saved preferences could not be read or name an unknown order. */
  preferencesFailure: string | null;
  /** The latest presentation; kept while a newer one loads. */
  presentation: CatalogPresentation | null;
  /** Why the latest presentation request failed. */
  catalogFailure: string | null;
  loading: boolean;
  /** Asks the core for the presentation again (after a command that changed the catalog). */
  reload: () => void;
  saveProjectSort: (sort: ProjectSort) => Promise<void>;
  saveSpecificationSort: (sort: SpecificationSort) => Promise<void>;
  /** Saves the manual order after dragging a project to insertion gap `gap` (core: `moved_manual_order`). */
  moveProject: (projectId: string, gap: number) => Promise<void>;
}

/**
 * Loads the sidebar catalog through `catalog_view` with the saved orders and `query`, and loads
 * it again when the change feed marks the cached catalog stale (`CatalogChanged`, `Resync`). The
 * previous presentation stays visible until the new one arrives, and a newer request supersedes
 * an older one.
 */
export function useCatalog(query: string): CatalogModel {
  const { cache, ready } = useWorkbenchData();
  const [preferences, setPreferences] = useState<PresentationPreferences | null>(null);
  const [preferencesFailure, setPreferencesFailure] = useState<string | null>(null);
  const [presentation, setPresentation] = useState<CatalogPresentation | null>(null);
  const [catalogFailure, setCatalogFailure] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [reloads, setReloads] = useState(0);
  const latestRequest = useRef(0);

  const [preferenceLoads, setPreferenceLoads] = useState(0);

  useEffect(() => {
    if (!ready) {
      return;
    }
    let current = true;
    presentationPreferences()
      .then((loaded) => {
        if (current) {
          setPreferences(loaded);
          setPreferencesFailure(
            catalogSortFrom(loaded) === undefined
              ? "The saved project or specification order is not recognised."
              : null,
          );
        }
      })
      .catch((error: unknown) => {
        if (current) {
          setPreferencesFailure(describeFailure(error));
        }
      });
    return () => {
      current = false;
    };
  }, [ready, preferenceLoads]);

  const sort = useMemo(
    () => (preferences === null ? undefined : catalogSortFrom(preferences)),
    [preferences],
  );

  useEffect(
    () =>
      cache.subscribe(entityKeys.catalog, () => {
        setReloads((count) => count + 1);
      }),
    [cache],
  );

  // Another window saved the orders: read them again, and the catalog follows from the new sort.
  useEffect(
    () =>
      cache.subscribe(entityKeys.settings("Presentation"), () => {
        setPreferenceLoads((count) => count + 1);
      }),
    [cache],
  );

  useEffect(() => {
    if (!ready || sort === undefined) {
      return;
    }
    const request = ++latestRequest.current;
    const searching = query.trim() !== "";
    const timer = setTimeout(
      () => {
        setLoading(true);
        const token = cache.requestToken();
        catalogView(sort, query, "Sidebar")
          .then((loaded) => {
            cache.store(entityKeys.catalog, loaded, loaded.catalog_generation, token);
            if (request === latestRequest.current) {
              setPresentation(loaded);
              setCatalogFailure(null);
            }
            // A notice announced a newer catalog while this one loaded.
            if (cache.read(entityKeys.catalog)?.stale === true) {
              setReloads((count) => count + 1);
            }
          })
          .catch((error: unknown) => {
            if (request === latestRequest.current) {
              setCatalogFailure(describeFailure(error));
            }
          })
          .finally(() => {
            if (request === latestRequest.current) {
              setLoading(false);
            }
          });
      },
      searching ? SEARCH_DELAY_MS : 0,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [cache, ready, sort, query, reloads]);

  const reload = useCallback(() => {
    setReloads((count) => count + 1);
  }, []);

  const save = useCallback(async (change: (saved: PresentationPreferences) => PresentationPreferences) => {
    await updatePresentationPreferences(change);
    setPreferenceLoads((count) => count + 1);
  }, []);

  const saveProjectSort = useCallback(
    async (projectSort: ProjectSort) => {
      if (preferences !== null) {
        await save((saved) => withProjectSort(saved, projectSort));
      }
    },
    [preferences, save],
  );

  const saveSpecificationSort = useCallback(
    async (specificationSort: SpecificationSort) => {
      if (preferences !== null) {
        await save((saved) => withSpecificationSort(saved, specificationSort));
      }
    },
    [preferences, save],
  );

  const moveProject = useCallback(
    async (projectId: string, gap: number) => {
      if (sort === undefined) {
        return;
      }
      const order = await movedManualOrder(sort, projectId, gap);
      await save((saved) => ({ ...saved, manual_project_order: order }));
    },
    [sort, save],
  );

  return {
    preferences,
    preferencesFailure,
    presentation,
    catalogFailure,
    loading,
    reload,
    saveProjectSort,
    saveSpecificationSort,
    moveProject,
  };
}
