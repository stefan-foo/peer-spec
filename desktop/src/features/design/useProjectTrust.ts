import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { ProjectRow } from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";

/**
 * The trust of a design's project (SPEC-024 D24), read again when the catalog changes (Trust… and
 * the Add project sheet change it). `known` is false until it was read, so a trusted project's
 * design loads once; `trust` is `null` for a specification with no open project or an unreadable one.
 */
export function useProjectTrust(projectId: string | null): { known: boolean; trust: string | null } {
  const { cache } = useWorkbenchData();
  // The project as last read; `row` is null for a specification with no open project.
  const [read, setRead] = useState<{ projectId: string | null; row: ProjectRow | null } | null>(null);
  useEffect(() => {
    if (projectId === null) return;
    let active = true;
    const readProject = () => {
      openedProject(projectId).then(
        (row) => {
          if (active) setRead({ projectId, row });
        },
        // Unreadable: the design is shown without a Trust… offer; the core still decides scripts.
        () => {
          if (active) setRead({ projectId, row: null });
        },
      );
    };
    readProject();
    const unsubscribe = cache.subscribe(entityKeys.catalog, readProject);
    return () => {
      active = false;
      unsubscribe();
    };
  }, [cache, projectId]);
  const known = projectId === null || read?.projectId === projectId;
  const trust = projectId === null || read?.projectId !== projectId ? null : (read.row?.trust ?? null);
  return { known, trust };
}
