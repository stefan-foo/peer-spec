import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { discussionInbox } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { stripRows } from "./homeModel";

/** What waits for the person across the catalog, as Home and the sidebar's Home row show it. */
export interface WaitingForYou {
  /** The strip's rows: the first inbox page's discussions that need input, are ready for review or are unread, in the core's order. */
  items: ReadonlyArray<DiscussionInboxRow>;
  /** The core's Waiting for you count (needs input plus ready for review), which the sidebar badge shows. */
  count: number;
  /** Why the latest read failed; `items` and `count` keep the last read meanwhile. */
  failure: string | null;
}

const nothingWaiting: WaitingForYou = { items: [], count: 0, failure: null };

/** The one entity this hook follows; a discussion change anywhere moves the inbox. */
const followedEntity = "waiting-for-you";
const followedKey = (): string => entityKeys.conversations;

/**
 * The only reader of the inbox in the window (Home's strip and the sidebar's Home count share one
 * instance through `HomeProvider`). Reads the first page of `discussion_inbox` when the window is
 * ready and again whenever the change feed reports a discussion group or the catalog changed; it
 * never polls, and reads never overtake each other. The core decides the groups, the counts and
 * the order; this only keeps the rows the strip shows.
 */
export function useWaitingForYou(): WaitingForYou {
  const { cache, ready } = useWorkbenchData();
  const [waiting, setWaiting] = useState<WaitingForYou>(nothingWaiting);

  const request = useCoalescedRead(followedEntity, followedKey, async (_id, isCurrent) => {
    try {
      const page = await discussionInbox();
      if (isCurrent()) {
        setWaiting({ items: stripRows(page.items), count: page.waiting_for_you_count, failure: null });
      }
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

  return waiting;
}
