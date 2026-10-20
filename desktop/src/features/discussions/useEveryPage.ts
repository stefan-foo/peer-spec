import { useEffect, useState } from "react";

import type { DiscussionList } from "./useDiscussionList";

/** Every page of `list` is loaded, or loading stopped on a failure; a list not shown has none. */
function settled(list: DiscussionList | null): boolean {
  return list === null || (!list.loading && (!list.hasMore || list.failure !== null));
}

/** Loads the next page of `list` while `active`, until it has none or a page fails. */
function useNextPages(list: DiscussionList | null, active: boolean): void {
  const hasMore = list?.hasMore ?? false;
  const loading = list?.loading ?? false;
  const failure = list?.failure ?? null;
  const loadMore = list?.loadMore;
  useEffect(() => {
    // A failed page stops here, so it cannot be asked for again and again; the next successful
    // reload clears the failure and loading goes on.
    if (active && hasMore && !loading && failure === null) loadMore?.();
  }, [active, hasMore, loading, failure, loadMore]);
}

/**
 * Loads every page of the needs-you, open and resolved lists (`null` while not shown) while
 * `active` (the list is in document order, which can only sort what is loaded), one page of each
 * list at a time; a change of order, of the lists or an unmount stops it. Returns whether the rows can be shown: every page was
 * loaded (or failed) once for `scope` since the order became active, so the first sorted list is
 * complete, and pages a later change adds (a reload that finds one more) arrive without hiding the
 * rows again. Always true while not `active`.
 */
export function useEveryPage(
  needsYou: DiscussionList,
  open: DiscussionList,
  resolved: DiscussionList | null,
  active: boolean,
  scope: string | null,
): boolean {
  useNextPages(needsYou, active);
  useNextPages(open, active);
  useNextPages(resolved, active);
  const complete = settled(needsYou) && settled(open) && settled(resolved);
  // The scope whose every page was loaded since the order became active.
  const [completed, setCompleted] = useState<string | null>(null);
  const latest = !active ? null : complete && scope !== null ? scope : completed;
  if (latest !== completed) setCompleted(latest);
  return !active || complete || (scope !== null && completed === scope);
}
