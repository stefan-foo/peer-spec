import { useCallback, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { describeFailure } from "../../ipc/host";
import { repositorySnapshot } from "../../ipc/repositories";
import type { RepositoryEntry } from "./repositoryModel";

const unread: RepositoryEntry = { snapshot: undefined, loading: false, failure: null };

/** The repository snapshots read so far, by project, and the explicit refresh. */
export interface Repositories {
  entries: ReadonlyMap<string, RepositoryEntry>;
  /** Reads `projectId` again. Reading never fetches, runs hooks or starts agents. */
  refresh: (projectId: string) => void;
}

/**
 * Reads the Git snapshot of the current project (`repository_snapshot`) when it is first
 * selected, when the catalog changes (a project refresh or a change on disk) and on explicit
 * refresh. The core publishes no repository-specific notice, so Git changes made elsewhere
 * (REQ-055.7) appear on refresh. A failed read keeps the previous snapshot and reports why;
 * snapshots of other projects are kept for their row badges.
 */
export function useRepositories(projectId: string | undefined): Repositories {
  const { cache, ready } = useWorkbenchData();
  const [entries, setEntries] = useState<ReadonlyMap<string, RepositoryEntry>>(new Map());
  const [reads, setReads] = useState(0);
  const latest = useRef(new Map<string, number>());

  useEffect(
    () =>
      cache.subscribe(entityKeys.catalog, () => {
        setReads((count) => count + 1);
      }),
    [cache],
  );

  const load = useCallback((id: string) => {
    const request = (latest.current.get(id) ?? 0) + 1;
    latest.current.set(id, request);
    const update = (change: (entry: RepositoryEntry) => RepositoryEntry) => {
      if (latest.current.get(id) === request) {
        setEntries((current) => new Map(current).set(id, change(current.get(id) ?? unread)));
      }
    };
    update((entry) => ({ ...entry, loading: true }));
    repositorySnapshot(id).then(
      (snapshot) => {
        update(() => ({ snapshot, loading: false, failure: null }));
      },
      (error: unknown) => {
        update((entry) => ({ ...entry, loading: false, failure: describeFailure(error) }));
      },
    );
  }, []);

  useEffect(() => {
    if (ready && projectId !== undefined) {
      load(projectId);
    }
  }, [ready, projectId, reads, load]);

  return { entries, refresh: load };
}
