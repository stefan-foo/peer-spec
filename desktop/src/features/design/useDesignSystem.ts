import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import type { DesignSystem } from "../../generated/bindings";
import { designSystem as readDesignSystem } from "../../ipc/projects";

/**
 * The design system of the project `projectId` (SPEC-024 REQ-235, D56), read again when the
 * catalog changes (the project chose or dropped one) or one of its documents changes; `null`
 * without a project, without a design system, or when it cannot be read (the design-system
 * actions are then not offered, D67). Reads only.
 */
export function useDesignSystem(projectId: string | null): DesignSystem | null {
  const [read, setRead] = useState<{ projectId: string; system: DesignSystem | null } | null>(null);
  const system = read !== null && read.projectId === projectId ? read.system : null;
  const changes = useEntityRevision(
    entityKeys.catalog,
    ...(system === null ? [] : [entityKeys.documents(system.specification_id)]),
  );
  useEffect(() => {
    if (projectId === null) return;
    let active = true;
    readDesignSystem(projectId).then(
      (found) => {
        if (active) setRead({ projectId, system: found });
      },
      () => {
        // A design system that cannot be read offers no actions; the canvas says why (REQ-235.2).
        if (active) setRead({ projectId, system: null });
      },
    );
    return () => {
      active = false;
    };
  }, [projectId, changes]);
  return system;
}
