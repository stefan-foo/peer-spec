import { useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { BellPage, DiscussionInboxPage, DiscussionInboxRow } from "../../generated/bindings";
import { bell, discussionInbox } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { stripRows } from "./homeModel";

/** One window read shared by Home, its sidebar count and Agent Status. Counts are core fields. */
export interface WaitingForYou {
  /** The strip's rows: the inbox rows that need input, are ready for review or are unread, in the core's order. */
  items: ReadonlyArray<DiscussionInboxRow>;
  /** The core's Waiting for you count (needs input plus ready for review) from the first inbox page. */
  count: number;
  inbox: DiscussionInboxPage | null;
  replies: BellPage | null;
  failure: string | null;
  more: boolean;
  showMore: () => void;
  refresh: () => void;
}

type Snapshot = Omit<WaitingForYou, "showMore" | "refresh">;
const initial: Snapshot = { items: [], count: 0, inbox: null, replies: null, failure: null, more: false };
const pageStep = 200;
const followedKey = (): string => entityKeys.conversations;

/**
 * The only reader of the inbox and the durable bell in the window (Home's strip, the sidebar's
 * Home count and Agent Status share one instance through `HomeProvider`). Reads bounded inbox
 * pages and the bell when the window is ready and again whenever the change feed reports a
 * discussion or catalog change; it never polls or navigates, and reads never overtake each other.
 * The core decides the groups, the count and the order.
 */
export function useWaitingForYou(): WaitingForYou {
  const { cache, ready } = useWorkbenchData();
  const [readLimit, setReadLimit] = useState(pageStep);
  const [waiting, setWaiting] = useState<Snapshot>(initial);
  const request = useCoalescedRead("waiting-for-you", followedKey, async (_id, isCurrent) => {
    try {
      const [first, replies] = await Promise.all([discussionInbox(), bell(readLimit)]);
      const items = [...first.items];
      let page = first;
      // Continue by the core's cursor; counts always come from the first core page.
      while (page.next_cursor !== null && items.length < readLimit && isCurrent()) {
        page = await discussionInbox(null, "Open", page.next_cursor);
        items.push(...page.items);
      }
      if (isCurrent())
        setWaiting({
          items: stripRows(items),
          count: first.waiting_for_you_count,
          inbox: { ...first, items, next_cursor: page.next_cursor, has_more: page.has_more },
          replies,
          failure: null,
          more: page.has_more || replies.items.length === readLimit,
        });
    } catch (error: unknown) {
      // Keep the last read visible with its failure instead of implying nothing waits.
      if (isCurrent()) setWaiting((held) => ({ ...held, failure: describeFailure(error) }));
    }
  });
  useEffect(
    () => (ready ? cache.subscribe(entityKeys.catalog, request) : undefined),
    [cache, ready, request],
  );
  const previous = useRef(readLimit);
  useEffect(() => {
    if (!ready || previous.current === readLimit) return;
    previous.current = readLimit;
    request();
  }, [ready, readLimit, request]);
  return {
    ...waiting,
    showMore: () => {
      setReadLimit((held) => held + pageStep);
    },
    refresh: request,
  };
}
