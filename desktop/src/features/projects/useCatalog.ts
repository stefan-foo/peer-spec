import { useCallback, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useSettingsRevision } from "../../app/useSettingsChanged";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  CatalogPresentation,
  CatalogSort,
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
import { catalogSortFrom, sameCatalogSort, withProjectSort, withSpecificationSort } from "./catalogSort";

/** How long a search waits for further typing before it asks the core. */
const SEARCH_DELAY_MS = 100;

/** The sidebar's catalog: saved orders, the presentation the core computed, and their failures. */
export interface CatalogModel {
  preferences: PresentationPreferences | null;
  /** Why the saved preferences could not be read or name an unknown order. */
  preferencesFailure: string | null;
  /** The latest presentation; kept while a newer one loads. */
  presentation: CatalogPresentation | null;
  /** Whether the displayed result was filtered, including while a replacement is loading. */
  presentationFiltered: boolean;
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
  const [result, setResult] = useState<{ presentation: CatalogPresentation; filtered: boolean } | null>(null);
  const [catalogFailure, setCatalogFailure] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [reloads, setReloads] = useState(0);
  const latestRequest = useRef(0);

  // Any window saved the presentation preferences, this one included: read the orders again.
  const preferencesRevision = useSettingsRevision("Presentation");
  // The saved orders, replaced only when a read changed one, so the catalog is not asked for again.
  const [sort, setSort] = useState<CatalogSort | undefined>(undefined);

  useEffect(() => {
    if (!ready) {
      return;
    }
    let current = true;
    presentationPreferences()
      .then((loaded) => {
        if (current) {
          setPreferences(loaded);
          const loadedSort = catalogSortFrom(loaded);
          setSort((held) =>
            held !== undefined && loadedSort !== undefined && sameCatalogSort(held, loadedSort)
              ? held
              : loadedSort,
          );
          setPreferencesFailure(
            loadedSort === undefined ? "The saved project or specification order is not recognised." : null,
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
  }, [ready, preferencesRevision]);

  useEffect(
    () =>
      cache.subscribe(entityKeys.catalog, () => {
        setReloads((count) => count + 1);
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
              setResult({ presentation: loaded, filtered: searching });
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

  // The save publishes a settings notice, which reads the orders again.
  const save = useCallback(async (change: (saved: PresentationPreferences) => PresentationPreferences) => {
    await updatePresentationPreferences(change);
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
    presentation: result?.presentation ?? null,
    presentationFiltered: result?.filtered ?? false,
    catalogFailure,
    loading,
    reload,
    saveProjectSort,
    saveSpecificationSort,
    moveProject,
  };
}
