import { useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import type { BellPage, DiscussionInboxPage } from "../../generated/bindings";
import { type WaitingDiscussion, bell, discussionInbox } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** One window read shared by Home, its sidebar count and Agent Status. Counts are core fields. */
export interface WaitingForYou {
  items: ReadonlyArray<WaitingDiscussion>;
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
const followedKey = (): string => entityKeys.conversations;

/** Reads bounded inbox pages and the durable bell after notices, never polls or navigates. */
export function useWaitingForYou(limit: number): WaitingForYou {
  const { cache, ready } = useWorkbenchData();
  const [pageLimit, setPageLimit] = useState(200);
  const readLimit = Math.max(limit, pageLimit);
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
          items: replies.items.filter(
            (row) => row.discussion.group === "NeedsInput" || row.discussion.group === "ReadyForReview",
          ),
          count: replies.attention_count,
          inbox: { ...first, items, next_cursor: page.next_cursor, has_more: page.has_more },
          replies,
          failure: null,
          more: page.has_more || replies.items.length === readLimit,
        });
    } catch (error: unknown) {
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
      setPageLimit((held) => held + 200);
    },
    refresh: request,
  };
}
