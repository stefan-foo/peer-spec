import { useEffect } from "react";

import type { SideChatParent } from "../../generated/bindings";
import { useSideChatOrigin, useUnpostedDrafts } from "./DiscussionsContext";
import { useDiscussionList } from "./useDiscussionList";

/** What is known about where a discussion came from. */
export type SideChatOrigin =
  | { kind: "reading" }
  /** The discussion is a side chat of this parent (deleted when `parent_title` is `null`). */
  | { kind: "sideChat"; parent: SideChatParent }
  | { kind: "discussion" };

/**
 * Where discussion `id` came from (SPEC-033 REQ-254.5): an unposted side chat carries its link on
 * its composer; a posted one is read from the specification's list of every discussion
 * (`discussion_summaries`, the filter that includes resolved ones), page by page until it is found.
 * `id` is `null` when no side chat is shown, which reads nothing.
 */
export function useSideChatParent(specificationId: string | null, id: string | null): SideChatOrigin {
  const unposted = useUnpostedDrafts().find((draft) => draft.id === id);
  const known = useSideChatOrigin(id);
  const posted = unposted === undefined && known === undefined && id !== null;
  const list = useDiscussionList(posted ? specificationId : null, "All");
  const summary = posted ? list.items.find((item) => item.id === id) : undefined;
  const { hasMore, loading, loadMore } = list;
  const searching = posted && specificationId !== null && summary === undefined;
  useEffect(() => {
    if (searching && hasMore && !loading) loadMore();
  }, [searching, hasMore, loading, loadMore]);

  if (known !== undefined) return { kind: "sideChat", parent: known };
  if (unposted !== undefined) {
    return unposted.side_chat_parent === null
      ? { kind: "discussion" }
      : { kind: "sideChat", parent: unposted.side_chat_parent };
  }
  if (summary !== undefined) {
    return summary.side_chat_parent === null
      ? { kind: "discussion" }
      : { kind: "sideChat", parent: summary.side_chat_parent };
  }
  return searching && (loading || hasMore) ? { kind: "reading" } : { kind: "discussion" };
}
