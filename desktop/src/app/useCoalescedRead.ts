import { useCallback, useEffect, useRef } from "react";

import { useWorkbenchData } from "./workbenchData";

/**
 * Follows one entity: runs `readOnce(id)` for `id`, and again whenever the change feed marks the
 * cache entry `keyOf(id)` stale. Reads are coalesced: requests arriving during a read cause one
 * more read, so reads never overtake each other and a burst of notices is not one read per notice.
 * `readOnce` keeps what it read only while `isCurrent()` holds (the entity is still the one
 * followed) and handles its own failures. Returns a request for another read (after an action
 * failed, for example).
 */
export function useCoalescedRead<Id extends string = string>(
  id: Id | null,
  keyOf: (id: Id) => string,
  readOnce: (id: Id, isCurrent: () => boolean) => Promise<void>,
): () => void {
  const { cache, ready } = useWorkbenchData();
  // The entity being followed, and the read in flight: a request during a read makes it read once more.
  const target = useRef<Id | null>(null);
  const flight = useRef<{ again: boolean } | null>(null);
  const latestRead = useRef(readOnce);
  useEffect(() => {
    latestRead.current = readOnce;
  });

  const read = useCallback(async () => {
    if (flight.current !== null) {
      flight.current.again = true;
      return;
    }
    const mine = { again: false };
    const requestArrived = (): boolean => mine.again;
    flight.current = mine;
    try {
      for (;;) {
        mine.again = false;
        const followed = target.current;
        if (followed === null) break;
        await latestRead.current(followed, () => target.current === followed);
        // A request that arrived during the read set `again` meanwhile.
        if (!requestArrived()) break;
      }
    } finally {
      flight.current = null;
    }
  }, []);

  useEffect(() => {
    target.current = id;
    if (!ready || id === null) return;
    void read();
    const unsubscribe = cache.subscribe(keyOf(id), () => {
      void read();
    });
    return () => {
      unsubscribe();
      target.current = null;
    };
  }, [cache, ready, id, keyOf, read]);

  return useCallback(() => {
    void read();
  }, [read]);
}
