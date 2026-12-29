import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { DiscussionAnchor, DiscussionOwner, Draft } from "../../generated/bindings";
import { listDrafts, ownerKey, readDraftAnchor, startReplyDraft } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import { useComposerRegistry } from "./ComposerSessions";

/** Anchor reads in flight at once; each reads the discussion's current source file. */
const anchorReadsInFlight = 4;

/** How many saved composers the core returns per page (`list_drafts`); fewer means the last page. */
const draftPageSize = 50;

const none: ReadonlyMap<string, DiscussionAnchor> = new Map();

/** The saved composers of one specification or project, as far as this window knows them. */
export interface DiscussionDrafts {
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
 * The composers of `owner`, a specification or a project (SPEC-008 T3.2, SPEC-014 project
 * discussions). A composer is a draft: an unposted
 * discussion (global or inline) that has text, or the reply composer of a posted discussion. The
 * core lists the saved ones (`list_drafts`), which is how an unsent discussion and its text come
 * back after a restart; empty composers exist only in the window that started them. A posted
 * discussion without a saved composer gets one when it is first shown.
 */
export function useDiscussionDrafts(owner: DiscussionOwner | null): DiscussionDrafts {
  const { ready } = useWorkbenchData();
  const registry = useComposerRegistry();
  // Callers keep `owner` stable while it names the same owner; the key compares it by value.
  const key = owner === null ? null : ownerKey(owner);
  const [state, setState] = useState<{
    key: string;
    drafts: ReadonlyArray<Draft>;
    anchors: ReadonlyMap<string, DiscussionAnchor>;
    /** The core's list of saved composers was read (or could not be). */
    listed: boolean;
    failure: string | null;
  } | null>(null);
  const replies = useRef(new Map<string, Promise<Draft>>());

  useEffect(() => {
    const listed = owner;
    if (!ready || key === null || listed === null) return;
    let current = true;
    const read = async () => {
      const found: Draft[] = [];
      let after = "";
      for (;;) {
        const page = await listDrafts(listed, after);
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
          const started = previous?.key === key ? previous.drafts : [];
          const known = new Set(found.map((draft) => draft.id));
          const mergedAnchors = previous?.key === key ? new Map([...anchors, ...previous.anchors]) : anchors;
          return {
            key,
            drafts: [...found, ...started.filter((draft) => !known.has(draft.id))].filter(
              (draft) => !registry.isReplaced(draft.id),
            ),
            anchors: new Map([...mergedAnchors].filter(([id]) => !registry.isReplaced(id))),
            listed: true,
            failure: null,
          };
        });
      },
      (error: unknown) => {
        if (current) {
          setState((previous) => ({
            key,
            drafts: previous?.key === key ? previous.drafts : [],
            anchors: previous?.key === key ? previous.anchors : none,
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
  }, [ready, key, owner, registry]);

  const forThisOwner = key !== null && state?.key === key ? state : null;
  const loaded = forThisOwner?.listed === true;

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
      if (key === null) return;
      setState((previous) => {
        const base =
          previous?.key === key ? previous : { key, drafts: [], anchors: none, listed: false, failure: null };
        return { ...base, ...change(base.drafts, base.anchors) };
      });
    },
    [key],
  );

  const add = useCallback(
    (draft: Draft, anchor?: DiscussionAnchor) => {
      // Known at once, so a thread shown before the next render starts no second reply composer.
      if (draft.conversation_id !== null && !registry.isReplaced(draft.id)) {
        replies.current.set(draft.conversation_id, Promise.resolve(draft));
      }
      update((drafts, anchors) => {
        if (registry.isReplaced(draft.id)) return { drafts, anchors };
        const known = drafts.find((each) => each.id === draft.id);
        const updated =
          known === undefined
            ? [draft, ...drafts]
            : known.revision < draft.revision
              ? drafts.map((each) => (each.id === draft.id ? draft : each))
              : drafts;
        return {
          drafts: updated,
          anchors: anchor === undefined ? anchors : new Map(anchors).set(draft.id, anchor),
        };
      });
    },
    [update, registry],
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
  useEffect(
    () =>
      registry.observeReplaced((ids) => {
        setState((previous) => {
          if (previous === null || !previous.drafts.some((draft) => ids.has(draft.id))) return previous;
          return {
            ...previous,
            drafts: previous.drafts.filter((draft) => !ids.has(draft.id)),
            anchors: new Map([...previous.anchors].filter(([id]) => !ids.has(id))),
          };
        });
      }),
    [registry],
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

  const known = forThisOwner?.drafts;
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
      drafts: forThisOwner?.drafts ?? [],
      anchors: forThisOwner?.anchors ?? none,
      loaded,
      failure: forThisOwner?.failure ?? null,
      add,
      remove,
      posted,
      replyDraft,
    }),
    [forThisOwner, loaded, add, remove, posted, replyDraft],
  );
}
