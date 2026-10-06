import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  DiscussionCursor,
  DiscussionFilter,
  DiscussionScope,
  DiscussionSummary,
} from "../../generated/bindings";
import { discussionSummaries } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** The posted discussions of one scope and filter, as far as they were loaded. */
export interface DiscussionList {
  items: ReadonlyArray<DiscussionSummary>;
  /** The core has another page after the loaded ones. */
  hasMore: boolean;
  loading: boolean;
  failure: string | null;
  /** Loads the next page; the selection and the loaded pages stay. */
  loadMore: () => void;
}

interface Loaded {
  key: string;
  /** The reload count this reading answered; an older one than the current means a newer is in flight. */
  reloads: number;
  items: ReadonlyArray<DiscussionSummary>;
  next: DiscussionCursor | null;
  failure: string | null;
}

const empty: DiscussionList = {
  items: [],
  hasMore: false,
  loading: true,
  failure: null,
  loadMore: () => undefined,
};

/**
 * One clock for every relative time in the window's discussion lists: a single timer, started by
 * the first subscriber and stopped with the last, fires at each local minute boundary. Rows read
 * the minute and never run timers of their own.
 */
const minuteClock = (() => {
  let now = Date.now();
  let timer: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();
  const schedule = () => {
    timer = setTimeout(
      () => {
        now = Date.now();
        for (const listener of [...listeners]) listener();
        schedule();
      },
      60_000 - (Date.now() % 60_000),
    );
  };
  return {
    subscribe: (listener: () => void): (() => void) => {
      listeners.add(listener);
      if (timer === null) {
        now = Date.now();
        schedule();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
      };
    },
    read: (): number => now,
  };
})();

/** The current time, updated once a minute, for compact relative times. */
export function useMinuteClock(): Date {
  const now = useSyncExternalStore(minuteClock.subscribe, minuteClock.read);
  return new Date(now);
}

/**
 * The list of `scope` and `filter` for a specification, newest activity first, as the core orders
 * and filters it (`discussion_summaries`). Changing the scope or filter loads the first page.
 * Any discussion change in the change feed, a change of what a discussion needs from the person
 * (`DiscussionAttentionChanged`: a run, question, suggestion or queued request) and a catalog
 * change (which can alter what is unattached) load the pages shown so far again, so the list
 * agrees with the core without moving the selection.
 */
export function useDiscussionList(
  specificationId: string | null,
  scope: DiscussionScope,
  filter: DiscussionFilter,
): DiscussionList {
  const { cache, ready } = useWorkbenchData();
  const key = `${specificationId ?? ""}\u0000${scope}\u0000${filter}`;
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [reloads, setReloads] = useState(0);
  // Pages shown for the current key, so a reload brings back as many.
  const pages = useRef({ key, count: 1 });
  const request = useRef(0);

  useEffect(() => {
    const reload = () => {
      setReloads((count) => count + 1);
    };
    const unsubscribers = [entityKeys.conversations, entityKeys.catalog].map((entity) =>
      cache.subscribe(entity, reload),
    );
    return () => {
      for (const unsubscribe of unsubscribers) unsubscribe();
    };
  }, [cache]);

  useEffect(() => {
    if (!ready || specificationId === null) return;
    if (pages.current.key !== key) pages.current = { key, count: 1 };
    const mine = ++request.current;
    const read = async (): Promise<Loaded> => {
      let items: DiscussionSummary[] = [];
      let cursor: DiscussionCursor | null = null;
      for (let page = 0; page < pages.current.count; page += 1) {
        const result = await discussionSummaries(specificationId, scope, filter, "LatestActivity", cursor);
        items = [...items, ...result.items];
        cursor = result.has_more ? result.next_cursor : null;
        if (cursor === null) break;
      }
      return { key, reloads, items, next: cursor, failure: null };
    };
    read().then(
      (result) => {
        if (request.current === mine) {
          // This reload superseded any "More" request in flight.
          setLoadingMore(false);
          setLoaded(result);
        }
      },
      (error: unknown) => {
        if (request.current === mine) {
          setLoadingMore(false);
          // The loaded pages stay; the failure says why they may be out of date.
          setLoaded((previous) => ({
            key,
            reloads,
            items: previous?.key === key ? previous.items : [],
            next: previous?.key === key ? previous.next : null,
            failure: describeFailure(error),
          }));
        }
      },
    );
  }, [ready, specificationId, scope, filter, key, reloads]);

  const loadMore = useCallback(() => {
    // While a reload is pending its result would replace the extra page, so wait for it.
    if (
      specificationId === null ||
      loaded?.key !== key ||
      loaded.reloads !== reloads ||
      loaded.next === null
    ) {
      return;
    }
    const { next } = loaded;
    const mine = ++request.current;
    setLoadingMore(true);
    discussionSummaries(specificationId, scope, filter, "LatestActivity", next).then(
      (result) => {
        if (request.current !== mine) return;
        setLoadingMore(false);
        pages.current = { key, count: pages.current.count + 1 };
        setLoaded((previous) => {
          if (previous?.key !== key) return previous;
          const known = new Set(previous.items.map((item) => item.id));
          return {
            key,
            reloads: previous.reloads,
            items: [...previous.items, ...result.items.filter((item) => !known.has(item.id))],
            next: result.has_more ? result.next_cursor : null,
            failure: null,
          };
        });
      },
      (error: unknown) => {
        if (request.current === mine) {
          setLoadingMore(false);
          setLoaded((previous) =>
            previous?.key === key ? { ...previous, failure: describeFailure(error) } : previous,
          );
        }
      },
    );
  }, [specificationId, scope, filter, key, loaded, reloads]);

  if (loaded?.key !== key) {
    return empty;
  }
  return {
    items: loaded.items,
    hasMore: loaded.next !== null,
    loading: loadingMore || loaded.reloads !== reloads,
    failure: loaded.failure,
    loadMore,
  };
}
