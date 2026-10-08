import { useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { discussionInbox } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** The open discussions of one project, as its page lists them. */
export interface ProjectDiscussions {
  /** The rows read so far, in the core's inbox order (what needs the person first). */
  items: ReadonlyArray<DiscussionInboxRow>;
  /** The first read finished (or failed). */
  loaded: boolean;
  failure: string | null;
  /** The core has more rows than were read. */
  more: boolean;
  showMore: () => void;
}

const pageLimit = 50;
const followedKey = (): string => entityKeys.conversations;

/**
 * The open discussions of `projectId` (REQ-076.5): the core's inbox limited to the project, which
 * lists its project discussions and its specifications' discussions in one order (Needs input,
 * Ready for review, Working, Unread, then the rest by activity). Read when the page shows the
 * project and again on every discussion change notice; it never polls. Show more continues by
 * the core's cursor.
 */
export function useProjectDiscussions(projectId: string | null): ProjectDiscussions {
  const [limit, setLimit] = useState(pageLimit);
  const [state, setState] = useState<{
    projectId: string;
    items: ReadonlyArray<DiscussionInboxRow>;
    failure: string | null;
    more: boolean;
  } | null>(null);
  // The limit is part of what is followed, so Show more reads again.
  useCoalescedRead(
    projectId === null ? null : `${projectId}\n${String(limit)}`,
    followedKey,
    async (followed, isCurrent) => {
      const [id = ""] = followed.split("\n");
      try {
        let page = await discussionInbox(id, "Open");
        const items = [...page.items];
        while (page.next_cursor !== null && items.length < limit && isCurrent()) {
          page = await discussionInbox(id, "Open", page.next_cursor);
          items.push(...page.items);
        }
        if (isCurrent()) setState({ projectId: id, items, failure: null, more: page.has_more });
      } catch (error: unknown) {
        // Keep the last rows visible with the failure instead of implying there are none.
        if (isCurrent()) {
          setState((held) => ({
            projectId: id,
            items: held?.projectId === id ? held.items : [],
            failure: describeFailure(error),
            more: false,
          }));
        }
      }
    },
  );
  const current = state !== null && state.projectId === projectId ? state : null;
  return {
    items: current?.items ?? [],
    loaded: current !== null,
    failure: current?.failure ?? null,
    more: current?.more ?? false,
    showMore: () => {
      setLimit((held) => held + pageLimit);
    },
  };
}
