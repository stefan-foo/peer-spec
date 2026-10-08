import { useCallback, useEffect, useMemo, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import { discussionSummaries, readConversationAnchor } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/** Anchor reads in flight at once; each reads the discussion's current source file. */
const anchorReadsInFlight = 6;

const none: ReadonlyMap<string, DiscussionAnchor> = new Map();
const noSummaries: ReadonlyMap<string, DiscussionSummary> = new Map();

/** The inline discussions of one specification and where the core finds each in current source. */
export interface SpecificationAnchors {
  /** The posted inline discussions, by id, with their original evidence and current attachment. */
  anchors: ReadonlyMap<string, DiscussionAnchor>;
  /** The same discussions as listed (title, resolved, unread), for the tabs of a block's discussions. */
  summaries: ReadonlyMap<string, DiscussionSummary>;
  /** The specification's anchors were read (with `failure` when some could not be); false while the first read runs. */
  loaded: boolean;
  /** Why some or all anchors could not be read. */
  failure: string | null;
  /** Reads the anchors again, for example after a reattachment. */
  reload: () => void;
}

async function allInlineDiscussions(specificationId: string): Promise<DiscussionSummary[]> {
  const found: DiscussionSummary[] = [];
  let cursor: string | null = null;
  for (;;) {
    const page = await discussionSummaries(specificationId, "Inline", "All", "OldestCreated", cursor);
    found.push(...page.items);
    if (!page.has_more || page.next_cursor === null) return found;
    cursor = page.next_cursor;
  }
}

/**
 * The posted inline discussions of `specificationId` with their anchors (`read_conversation_anchor`),
 * which the reader needs for its markers and the list for each row's attachment. The core finds
 * every location; this reads them all, whatever the list's filter, and again when a discussion,
 * the catalog or a document an anchor names changes.
 */
export function useSpecificationAnchors(specificationId: string | null): SpecificationAnchors {
  const { cache, ready } = useWorkbenchData();
  const [loaded, setLoaded] = useState<{
    specificationId: string;
    anchors: ReadonlyMap<string, DiscussionAnchor>;
    summaries: ReadonlyMap<string, DiscussionSummary>;
    failure: string | null;
  } | null>(null);
  const [reloads, setReloads] = useState(0);
  const reload = useCallback(() => {
    setReloads((count) => count + 1);
  }, []);
  // The files the loaded anchors name, so a change to one of them reads the anchors again.
  const [watched, setWatched] = useState<string>("");

  useEffect(() => {
    if (specificationId === null) return;
    const unsubscribers = [entityKeys.conversations, entityKeys.catalog].map((key) =>
      cache.subscribe(key, reload),
    );
    for (const path of watched === "" ? [] : watched.split("\u0000")) {
      unsubscribers.push(cache.subscribe(entityKeys.document(specificationId, path), reload));
    }
    return () => {
      for (const unsubscribe of unsubscribers) unsubscribe();
    };
  }, [cache, specificationId, watched, reload]);

  useEffect(() => {
    if (!ready || specificationId === null) return;
    let current = true;
    const read = async () => {
      const discussions = await allInlineDiscussions(specificationId);
      const anchors = new Map<string, DiscussionAnchor>();
      let failure: string | null = null;
      for (let start = 0; start < discussions.length; start += anchorReadsInFlight) {
        const batch = discussions.slice(start, start + anchorReadsInFlight);
        const results = await Promise.allSettled(batch.map((item) => readConversationAnchor(item.id)));
        results.forEach((result, index) => {
          const id = batch[index]?.id;
          if (id === undefined) return;
          if (result.status === "fulfilled") {
            if (result.value !== null) anchors.set(id, result.value);
          } else {
            failure ??= describeFailure(result.reason);
          }
        });
      }
      const summaries = new Map(discussions.map((item) => [item.id, item]));
      return { anchors, summaries, failure };
    };
    read().then(
      ({ anchors, summaries, failure }) => {
        if (!current) return;
        setLoaded({ specificationId, anchors, summaries, failure });
        const paths = [...new Set([...anchors.values()].map((anchor) => anchor.original.relative_path))];
        setWatched(paths.sort().join("\u0000"));
      },
      (error: unknown) => {
        if (current) {
          setLoaded({
            specificationId,
            anchors: none,
            summaries: noSummaries,
            failure: describeFailure(error),
          });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready, specificationId, reloads]);

  return useMemo(
    () =>
      loaded?.specificationId === specificationId
        ? {
            anchors: loaded.anchors,
            summaries: loaded.summaries,
            loaded: true,
            failure: loaded.failure,
            reload,
          }
        : { anchors: none, summaries: noSummaries, loaded: false, failure: null, reload },
    [loaded, specificationId, reload],
  );
}
