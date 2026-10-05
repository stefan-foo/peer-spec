import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionAnchor, Draft } from "../../generated/bindings";
import { listDrafts, readDraftAnchor, startReplyDraft } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";

/** Anchor reads in flight at once; each reads the discussion's current source file. */
const anchorReadsInFlight = 4;

/** How many saved composers the core returns per page (`list_drafts`); fewer means the last page. */
const draftPageSize = 50;

const none: ReadonlyMap<string, DiscussionAnchor> = new Map();

/** The saved composers of one specification, as far as this window knows them. */
export interface SpecificationDrafts {
  /** Every composer the core listed, and those this window started. */
  drafts: ReadonlyArray<Draft>;
  /** The unposted inline composers' source evidence and where the core finds it now, by draft id. */
  anchors: ReadonlyMap<string, DiscussionAnchor>;
  /** The saved composers were read; before that an unposted composer from an earlier run is not known yet. */
  loaded: boolean;
  failure: string | null;
  /** A composer this window started (it is not saved until it has text). */
  add: (draft: Draft, anchor?: DiscussionAnchor) => void;
  /** Forgets an unposted composer that was emptied or left. */
  remove: (draftId: string) => void;
  /** An unposted composer became the discussion `conversationId`. */
  posted: (draftId: string, conversationId: string) => void;
  /** The reply composer of a posted discussion: the one saved for it, else a new one. */
  replyDraft: (conversationId: string) => Promise<Draft>;
}

/**
 * The composers of `specificationId` (SPEC-008 T3.2). A composer is a draft: an unposted
 * discussion (global or inline) that has text, or the reply composer of a posted discussion. The
 * core lists the saved ones (`list_drafts`), which is how an unsent discussion and its text come
 * back after a restart; empty composers exist only in the window that started them. A posted
 * discussion without a saved composer gets one when it is first shown.
 */
export function useSpecificationDrafts(specificationId: string | null): SpecificationDrafts {
  const { ready } = useWorkbenchData();
  const [state, setState] = useState<{
    specificationId: string;
    drafts: ReadonlyArray<Draft>;
    anchors: ReadonlyMap<string, DiscussionAnchor>;
    /** The core's list of saved composers was read (or could not be). */
    listed: boolean;
    failure: string | null;
  } | null>(null);
  const replies = useRef(new Map<string, Promise<Draft>>());

  useEffect(() => {
    if (!ready || specificationId === null) return;
    let current = true;
    const read = async () => {
      const found: Draft[] = [];
      let after = "";
      for (;;) {
        const page = await listDrafts(specificationId, after);
        found.push(...page);
        const last = page.at(-1);
        if (last === undefined || page.length < draftPageSize) break;
        after = last.id;
      }
      const anchors = new Map<string, DiscussionAnchor>();
      const unposted = found.filter((draft) => draft.conversation_id === null && draft.scope === "Inline");
      for (let start = 0; start < unposted.length; start += anchorReadsInFlight) {
        const batch = unposted.slice(start, start + anchorReadsInFlight);
        const results = await Promise.allSettled(batch.map((draft) => readDraftAnchor(draft.id)));
        results.forEach((result, index) => {
          const id = batch[index]?.id;
          if (id !== undefined && result.status === "fulfilled" && result.value !== null) {
            anchors.set(id, result.value);
          }
        });
      }
      return { found, anchors };
    };
    read().then(
      ({ found, anchors }) => {
        if (!current) return;
        // Composers this window started while the list was being read stay.
        setState((previous) => {
          const started = previous?.specificationId === specificationId ? previous.drafts : [];
          const known = new Set(found.map((draft) => draft.id));
          return {
            specificationId,
            drafts: [...found, ...started.filter((draft) => !known.has(draft.id))],
            anchors:
              previous?.specificationId === specificationId
                ? new Map([...anchors, ...previous.anchors])
                : anchors,
            listed: true,
            failure: null,
          };
        });
      },
      (error: unknown) => {
        if (current) {
          setState((previous) => ({
            specificationId,
            drafts: previous?.specificationId === specificationId ? previous.drafts : [],
            anchors: previous?.specificationId === specificationId ? previous.anchors : none,
            // Composers can still be used; a saved one the list would have shown stays out of sight.
            listed: true,
            failure: `Saved discussions in progress could not be read: ${describeFailure(error)}`,
          }));
        }
      },
    );
    return () => {
      current = false;
    };
  }, [ready, specificationId]);

  const forThisSpecification = state?.specificationId === specificationId ? state : null;
  const loaded = forThisSpecification?.listed === true;

  const update = useCallback(
    (
      change: (
        drafts: ReadonlyArray<Draft>,
        anchors: ReadonlyMap<string, DiscussionAnchor>,
      ) => {
        drafts: ReadonlyArray<Draft>;
        anchors: ReadonlyMap<string, DiscussionAnchor>;
      },
    ) => {
      if (specificationId === null) return;
      setState((previous) => {
        const base =
          previous?.specificationId === specificationId
            ? previous
            : { specificationId, drafts: [], anchors: none, listed: false, failure: null };
        return { ...base, ...change(base.drafts, base.anchors) };
      });
    },
    [specificationId],
  );

  const add = useCallback(
    (draft: Draft, anchor?: DiscussionAnchor) => {
      update((drafts, anchors) => ({
        drafts: drafts.some((known) => known.id === draft.id) ? drafts : [draft, ...drafts],
        anchors: anchor === undefined ? anchors : new Map(anchors).set(draft.id, anchor),
      }));
    },
    [update],
  );
  const remove = useCallback(
    (draftId: string) => {
      update((drafts, anchors) => {
        const remaining = new Map(anchors);
        remaining.delete(draftId);
        return { drafts: drafts.filter((draft) => draft.id !== draftId), anchors: remaining };
      });
    },
    [update],
  );
  const posted = useCallback(
    (draftId: string, conversationId: string) => {
      update((drafts, anchors) => {
        const remaining = new Map(anchors);
        remaining.delete(draftId);
        return {
          drafts: drafts.map((draft) =>
            draft.id === draftId ? { ...draft, conversation_id: conversationId } : draft,
          ),
          anchors: remaining,
        };
      });
    },
    [update],
  );

  const known = forThisSpecification?.drafts;
  const replyDraft = useCallback(
    (conversationId: string): Promise<Draft> => {
      const saved = known?.find((draft) => draft.conversation_id === conversationId);
      if (saved !== undefined) return Promise.resolve(saved);
      let pending = replies.current.get(conversationId);
      if (pending === undefined) {
        pending = startReplyDraft(conversationId, crypto.randomUUID()).then(
          (draft) => {
            add(draft);
            return draft;
          },
          (error: unknown) => {
            replies.current.delete(conversationId);
            throw error;
          },
        );
        replies.current.set(conversationId, pending);
      }
      return pending;
    },
    [known, add],
  );

  return useMemo(
    () => ({
      drafts: forThisSpecification?.drafts ?? [],
      anchors: forThisSpecification?.anchors ?? none,
      loaded,
      failure: forThisSpecification?.failure ?? null,
      add,
      remove,
      posted,
      replyDraft,
    }),
    [forThisSpecification, loaded, add, remove, posted, replyDraft],
  );
}
