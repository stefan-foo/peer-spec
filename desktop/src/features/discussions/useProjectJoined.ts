import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionOwner } from "../../generated/bindings";
import { completeCatalogRows } from "../../ipc/catalog";
import { replicaStatus } from "../../ipc/collaboration";

/**
 * Whether `owner` is a project that was created by joining a shared specification: a replica
 * project, whose discussions are the host's and which the core refuses to delete locally. Only a
 * project owner can be one; a specification owner reads its own replica through `useSharing`.
 * The projects carry no such flag, so this reads the replica state of the project's specifications.
 *
 * `null` until read, and when it could not be read: an interface offers nothing the core may
 * refuse until it knows. Read again whenever the change feed reports a catalog or sharing change.
 * `owner` must keep its identity between renders.
 */
export function useProjectJoined(owner: DiscussionOwner | null): boolean | null {
  const { cache, ready } = useWorkbenchData();
  const projectId = owner !== null && "Project" in owner ? owner.Project.project_id : null;
  const [reloads, setReloads] = useState(0);
  const [reading, setReading] = useState<{ projectId: string; joined: boolean } | null>(null);

  useEffect(() => {
    const reload = () => {
      setReloads((count) => count + 1);
    };
    const stops = [
      cache.subscribe(entityKeys.catalog, reload),
      cache.subscribe(entityKeys.collaboration, reload),
    ];
    return () => {
      for (const stop of stops) stop();
    };
  }, [cache]);

  useEffect(() => {
    if (!ready || projectId === null) return;
    let current = true;
    completeCatalogRows()
      .then((rows) =>
        Promise.all(rows.filter((row) => row.project_id === projectId).map((row) => replicaStatus(row.id))),
      )
      .then(
        (replicas) => {
          if (current) setReading({ projectId, joined: replicas.some((replica) => replica !== null) });
        },
        () => {
          if (current) setReading(null);
        },
      );
    return () => {
      current = false;
    };
  }, [ready, projectId, reloads]);

  if (projectId === null) return false;
  return reading?.projectId === projectId ? reading.joined : null;
}
