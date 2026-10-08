import { useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import { type WaitingDiscussion, waitingDiscussions } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** What waits for the person across the catalog, as Home and the sidebar's Home row show it. */
export interface WaitingForYou {
  /** The core's first discussions that need the person, attention first; at most the requested limit. */
  items: ReadonlyArray<WaitingDiscussion>;
  /** How many discussions wait in all, which may exceed `items`. */
  count: number;
  /** Why the latest read failed; `items` and `count` keep the last read meanwhile. */
  failure: string | null;
}

const nothingWaiting: WaitingForYou = { items: [], count: 0, failure: null };

/** The one entity this hook follows; a discussion change anywhere moves the waiting list. */
const followedEntity = "waiting-for-you";
const followedKey = (): string => entityKeys.conversations;

/**
 * The only reader of waiting discussions in the window (Home's strip and the sidebar's Home count
 * share one instance through `HomeProvider`). Reads `waiting_discussions(limit)` from the core
 * when the window is ready, again whenever the change feed reports a discussion or the catalog
 * changed, and again when `limit` changes; it never polls, and reads never overtake each other.
 * The core decides what waits and in what order; a later core inbox replaces the read here and
 * keeps this shape.
 */
export function useWaitingForYou(limit: number): WaitingForYou {
  const { cache, ready } = useWorkbenchData();
  const [waiting, setWaiting] = useState<WaitingForYou>(nothingWaiting);

  const request = useCoalescedRead(followedEntity, followedKey, async (_id, isCurrent) => {
    try {
      const read = await waitingDiscussions(limit);
      if (isCurrent()) setWaiting({ items: read.items, count: read.total_count, failure: null });
    } catch (error: unknown) {
      // Keep the last read visible with its failure instead of implying nothing waits.
      if (isCurrent()) setWaiting((held) => ({ ...held, failure: describeFailure(error) }));
    }
  });

  // A project or specification opened, closed or renamed changes which discussions count.
  useEffect(
    () => (ready ? cache.subscribe(entityKeys.catalog, request) : undefined),
    [cache, ready, request],
  );
  // The first read belongs to `useCoalescedRead`; a later change of the limit reads again.
  const readLimit = useRef(limit);
  useEffect(() => {
    if (!ready || readLimit.current === limit) return;
    readLimit.current = limit;
    request();
  }, [ready, limit, request]);

  return waiting;
}
