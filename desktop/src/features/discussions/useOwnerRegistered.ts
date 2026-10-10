import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionOwner } from "../../generated/bindings";
import { ownerRegistered } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";

/** Whether the catalog still holds the owner of a discussion, and why that could not be read. */
export interface OwnerRegistration {
  /** `false` once the catalog no longer holds the owner (its project was closed); `null` until read. */
  registered: boolean | null;
  failure: string | null;
}

/**
 * Whether `owner` (a specification, or a project) is still in the complete catalog (every
 * registered specification, whether or not its source is available or the sidebar shows it, and
 * every opened project), read again whenever the change feed reports a catalog change. Closing a
 * project removes it and its specifications from the catalog, which is what a window of one of
 * their discussions waits for. `owner` must keep its identity between renders.
 */
export function useOwnerRegistered(owner: DiscussionOwner): OwnerRegistration {
  const { cache, ready } = useWorkbenchData();
  const [reloads, setReloads] = useState(0);
  const [state, setState] = useState<OwnerRegistration>({ registered: null, failure: null });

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
    ownerRegistered(owner).then(
      (registered) => {
        if (current) setState({ registered, failure: null });
      },
      (error: unknown) => {
        if (current) setState((previous) => ({ ...previous, failure: describeFailure(error) }));
      },
    );
    return () => {
      current = false;
    };
  }, [ready, owner, reloads]);

  return state;
}
