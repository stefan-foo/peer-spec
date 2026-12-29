import {
  type ReactNode,
  createContext,
  useContext,
  useCallback,
  useEffect,
  useRef,
  useLayoutEffect,
  useMemo,
  useState,
} from "react";

import { ValueStore, useStoreValue } from "../../app/valueStore";
import type {
  DiscussionAnchor,
  DiscussionFork,
  DiscussionOwner,
  Draft,
  ScreenOnCanvas,
  SideChatParent,
  SubmitReceipt,
} from "../../generated/bindings";
import {
  ownerKey,
  projectOwner,
  releaseEmptyInlineDraft,
  specificationOwner,
  startNewDiscussion,
  startSideChatDraft,
} from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import { canComment } from "../collaboration/collaborationModel";
import { useSharing } from "../collaboration/useSharing";
import { QuestionSessionsProvider } from "../agent/QuestionSessions";
import { ReviewNavigationProvider } from "../review/ReviewNavigation";
import { AgentModelsProvider } from "../composer/AgentModels";
import { ComposerSessionsProvider, useComposerRegistry } from "../composer/ComposerSessions";
import { type DiscussionDrafts, useDiscussionDrafts } from "../composer/useDiscussionDrafts";
import { type Insertion, joinProjections } from "../composer/mentionProjection";
import { attachmentOf } from "./discussionModel";
import { type SpecificationAnchors, useSpecificationAnchors } from "./useSpecificationAnchors";

/** An inline discussion waiting for the reader to show it the passage it is to be attached to. */
export interface ReattachRequest {
  conversationId: string;
  specificationId: string;
  /** The attachment version the person saw; the core refuses the reattachment if it moved. */
  anchorVersion: number;
}

/** A request for the reader to bring an inline discussion's passage into view. */
export interface RevealRequest {
  conversationId: string;
  /** The document the passage is in. */
  path: string;
  /** Tells a repeated request for the same discussion from a stale one. */
  serial: number;
}

/** Whose discussions are shown and what the person may do with them. */
export interface DiscussionScope {
  /** Whose discussions are shown: the shown specification, the shown project page, or `null`. */
  owner: DiscussionOwner | null;
  /** The specification whose discussions are shown, or `null` when none is selected. */
  specificationId: string | null;
  /**
   * Whether the person may post in the shown specification's discussions: always, except as a
   * Viewer of a joined specification (the core reports the role; composers are not drawn then).
   */
  canComment: boolean;
}

/** The owner's selected discussion or unposted composer, and whether the panel shows it. */
export interface DiscussionSelection {
  /** The selected discussion of the owner; kept while the panel shows the list. */
  selectedId: string | null;
  /** The selected unposted discussion (a composer that has not posted its first message), or `null`. */
  selectedDraftId: string | null;
  /** The panel shows the selected discussion's thread (or unposted composer) instead of the list. */
  threadOpen: boolean;
}

/** What the Discussions panel's list shows besides the discussions. */
export interface DiscussionListOptions {
  /** The list shows the Resolved group after Needs you and Open. */
  showResolved: boolean;
  /** Why a new discussion could not be started. */
  creationFailure: string | null;
  /** The discussions whose side chats the list hides under them. */
  collapsedSideChats: ReadonlySet<string>;
}

/** What changes the discussions state; stable while the shown owner stays the same. */
export interface DiscussionActions {
  setShowResolved: (shown: boolean) => void;
  /** Hides or shows the side chats nested under a discussion's row. */
  setSideChatsCollapsed: (discussionId: string, collapsed: boolean) => void;
  /** Selects a discussion in the list without opening its thread (the arrow keys). */
  select: (id: string | null) => void;
  /** Back to the list; the selection stays, so the list shows the row the thread was. */
  showList: () => void;
  /**
   * Opens an attached inline discussion's thread in the panel and brings its passage into view:
   * the document it is in is shown and scrolled to the passage.
   */
  selectAtPassage: (id: string) => void;
  selectDraft: (id: string) => void;
  /** Opens an unposted discussion's composer in the panel. */
  openDraft: (id: string) => void;
  /** Opens a discussion's thread in the panel. */
  openDiscussion: (id: string) => void;
  /** The same for a discussion of any specification, which the caller shows (a notification names it). */
  openDiscussionIn: (specificationId: string, id: string) => void;
  /** Selects a project discussion, which its project page shows once the caller shows that project. */
  openProjectDiscussion: (projectId: string, id: string) => void;
  /**
   * After Create specification (REQ-081.3): selects the new specification at `path` (or without a
   * document when `path` is `null`), with the discussion that moved into it open in the panel.
   * `null` where the window cannot select a specification (a discussion's own window).
   */
  openCreatedSpecification:
    ((specificationId: string, conversationId: string, path: string | null) => void) | null;
  /** Starts an unposted specification-wide discussion and opens its composer in the panel. */
  newDiscussion: () => void;
  /**
   * Prefills `/design` in an unposted discussion of `specificationId` and opens its composer in
   * the panel; the specification is shown
   * first when it is not. Does nothing where the window cannot select a specification. `canvas`
   * asks for the screen from a canvas of it (Add ▸ New screen…, REQ-237.2).
   */
  designScreen: (specificationId: string, canvas?: ScreenOnCanvas | null) => void;
  dismissCreationFailure: () => void;
  /** An unposted composer posted its first message: the discussion it became replaces it everywhere. */
  adoptPosted: (draftId: string, receipt: SubmitReceipt) => void;
  /** An unposted inline discussion was just started on a target in the reader: keeps its composer. */
  beginInlineDraft: (draft: Draft, anchor: DiscussionAnchor | null) => void;
  /** Forgets an unposted discussion nothing was written in, unless the panel shows it. */
  forgetEmptyDraft: (draftId: string) => void;
  beginReattach: (request: ReattachRequest) => void;
  /** Clears the pending reattachment. An asynchronous completion passes the request it handled. */
  cancelReattach: (expected?: ReattachRequest) => void;
  /** Shows the document an attached inline discussion is on and brings its passage into view. */
  showInDocument: (conversationId: string) => void;
  /** The same for an unposted inline discussion. */
  showDraftInDocument: (draftId: string) => void;
  /** The reader focused the requested marker. */
  revealed: (serial: number) => void;
  /**
   * Shows the discussion just forked from `sourceId`, with its empty composer, unless another one was opened
   * meanwhile: the fork is then only listed. Returns whether it is shown.
   */
  openFork: (sourceId: string, fork: DiscussionFork) => boolean;
  /**
   * Starts a side chat of the posted message `messageId` of discussion `parentId`, about `excerpt`
   * (SPEC-033 REQ-253), and shows it beside the parent. Rejects with the core's refusal.
   */
  startSideChat: (parentId: string, messageId: string, excerpt: string) => Promise<void>;
  /**
   * Shows side chat `id` (a discussion's id, or an unposted side chat's draft id) beside the open thread
   * of `parentId`, replacing the one shown (D17). It is transient view state: never saved or restored.
   */
  showSideChat: (parentId: string, id: string) => void;
  /**
   * Closes the side chat shown beside `parentId`, if there is one; an empty unposted one is forgotten
   * (D21). The side chat is kept: closing never deletes.
   */
  closeSideChat: (parentId: string) => void;
  /**
   * Opens side chat `id` from a list row or a notification, where `origin` says where it came from:
   * its parent's thread with the side chat beside it (REQ-254.3), or the side chat alone in place of a
   * thread when the parent was deleted (REQ-254.4).
   */
  openSideChat: (id: string, origin: SideChatParent) => void;
  /**
   * Adds `insertion` (a passage reference, SPEC-018 D19) at the end of the composer of the
   * discussion the panel shows, after a space when its text does not end in one. Rejects when no
   * thread is open or its composer cannot be opened.
   */
  insertInOpenComposer: (insertion: Insertion) => Promise<void>;
}

/** Everything the discussions state holds, as {@link useDiscussions} returns it. */
export interface DiscussionsState
  extends DiscussionScope, DiscussionSelection, DiscussionListOptions, DiscussionActions {
  /** The inline discussions of the specification with their current attachment. */
  anchors: SpecificationAnchors;
  /** The composers of the owner: unposted discussions and the reply composers of posted ones. */
  drafts: DiscussionDrafts;
  reattach: ReattachRequest | null;
  reveal: RevealRequest | null;
}

type Selection = {
  /** The owner the selection belongs to (its `ownerKey`). */
  owner: string;
  kind: "conversation" | "draft";
  id: string;
  /** The panel shows its thread or composer, not the list. */
  open: boolean;
};

/** The selection store: the scope it applies to, the per-owner selection and the reader's requests. */
interface SelectionState {
  scope: DiscussionScope;
  /** `ownerKey` of the scope's owner. */
  scopeKey: string | null;
  /** Kept for the window's lifetime; it applies while its owner is shown. */
  selection: Selection | null;
  /** The selection of the shown owner, derived from the two above; its identity changes only with its values. */
  shown: DiscussionSelection;
  reattach: ReattachRequest | null;
  reveal: RevealRequest | null;
  /**
   * The side chat shown beside the open thread of `parentId` (D17): one at a time, never saved. It is
   * cleared when the parent's thread goes away.
   */
  sideChat: { parentId: string; id: string } | null;
  /** The serial of the latest reveal request, never reused. */
  revealSerial: number;
}

/** The drafts store: the owner's composers and, derived from them, the unposted ones the list shows. */
interface DraftsState {
  drafts: DiscussionDrafts;
  /** The composers that have not posted their first message; its identity changes only with them. */
  unposted: ReadonlyArray<Draft>;
}

/** The four stores of DD-04, created once per provider. */
interface DiscussionsStores {
  selection: ValueStore<SelectionState>;
  list: ValueStore<DiscussionListOptions>;
  drafts: ValueStore<DraftsState>;
  anchors: ValueStore<SpecificationAnchors>;
}

interface DiscussionsContextValue {
  stores: DiscussionsStores;
  actions: DiscussionActions;
}

const noSelection: DiscussionSelection = { selectedId: null, selectedDraftId: null, threadOpen: false };

/** The selection of the owner `key` names: `null` when the selection belongs to another owner. */
function selectionOf(selection: Selection | null, key: string | null): Selection | null {
  return selection !== null && selection.owner === key ? selection : null;
}

/** `state` with `shown` derived again, keeping its identity when its values are unchanged. */
function withShown(state: SelectionState): SelectionState {
  const current = selectionOf(state.selection, state.scopeKey);
  const selectedId = current?.kind === "conversation" ? current.id : null;
  const selectedDraftId = current?.kind === "draft" ? current.id : null;
  const threadOpen = current?.open === true;
  const previous = state.shown;
  if (
    previous.selectedId === selectedId &&
    previous.selectedDraftId === selectedDraftId &&
    previous.threadOpen === threadOpen
  ) {
    return state;
  }
  return { ...state, shown: { selectedId, selectedDraftId, threadOpen } };
}

/** A side chat is shown while its parent's thread is not open (the list, another discussion or owner). */
function sideChatOrphaned({ sideChat, shown }: SelectionState): boolean {
  return sideChat !== null && !(shown.threadOpen && shown.selectedId === sideChat.parentId);
}

/** The drafts state for `drafts`, keeping `unposted` from `previous` when the same composers are unposted. */
function draftsState(drafts: DiscussionDrafts, previous: DraftsState | null): DraftsState {
  const unposted = drafts.drafts.filter((draft) => draft.conversation_id === null);
  const kept =
    previous !== null &&
    previous.unposted.length === unposted.length &&
    previous.unposted.every((draft, index) => draft === unposted[index]);
  return { drafts, unposted: kept ? previous.unposted : unposted };
}

const DiscussionsContext = createContext<DiscussionsContextValue | null>(null);

/**
 * Presentation state of the discussions of the shown specification or project page (`owner`); a
 * project has no document, so only its selected discussion and composers apply. For a
 * specification: whether the list shows Resolved, the selected discussion or unposted composer and
 * whether the panel shows its thread, a pending reattachment and a request to reveal a passage.
 * The selection is kept per owner for the window's lifetime, so navigation keeps what was chosen,
 * and so do the composers' unsent text (the composer sessions). It reads the specification's inline
 * anchors once for the list and the reader's markers, and its saved composers for the unposted
 * discussions that survive a restart. `openDocument` selects a document in the app (a passage's
 * document) and `showPanel` opens the Discussions panel when a thread is opened.
 *
 * The state lives in four stores (selection, list, drafts, anchors; SPEC-015 DD-04) that components
 * read with selector hooks, so a change re-renders only the components that read what changed
 * (REQ-098.1). The actions are stable while the shown owner stays the same.
 */
export function DiscussionsProvider(props: {
  /** Kept stable while it names the same owner. */
  owner: DiscussionOwner | null;
  openDocument?: (specificationId: string, path: string) => void;
  /** Selects a specification without a document (the main window only). */
  openSpecification?: (specificationId: string) => void;
  /** Opens the Discussions panel (the main window only). */
  showPanel?: () => void;
  children: ReactNode;
}) {
  return (
    <ComposerSessionsProvider>
      <QuestionSessionsProvider>
        <AgentModelsProvider>
          <DiscussionsStateProvider {...props} />
        </AgentModelsProvider>
      </QuestionSessionsProvider>
    </ComposerSessionsProvider>
  );
}

function DiscussionsStateProvider({
  owner,
  openDocument,
  openSpecification,
  showPanel,
  children,
}: {
  owner: DiscussionOwner | null;
  openDocument?: (specificationId: string, path: string) => void;
  openSpecification?: (specificationId: string) => void;
  showPanel?: () => void;
  children: ReactNode;
}) {
  const specificationId =
    owner !== null && "Specification" in owner ? owner.Specification.specification_id : null;
  const shownKey = owner === null ? null : ownerKey(owner);
  const anchors = useSpecificationAnchors(specificationId);
  const replica = useSharing(specificationId).sharing?.replica ?? null;
  const mayComment = canComment(replica);
  const drafts = useDiscussionDrafts(owner);
  const registry = useComposerRegistry();

  const scope = useMemo<DiscussionScope>(
    () => ({ owner, specificationId, canComment: mayComment }),
    [owner, specificationId, mayComment],
  );
  const [stores] = useState<DiscussionsStores>(() => ({
    selection: new ValueStore<SelectionState>({
      scope,
      scopeKey: shownKey,
      selection: null,
      shown: noSelection,
      reattach: null,
      reveal: null,
      sideChat: null,
      revealSerial: 0,
    }),
    list: new ValueStore<DiscussionListOptions>({
      showResolved: false,
      creationFailure: null,
      collapsedSideChats: new Set(),
    }),
    drafts: new ValueStore<DraftsState>(draftsState(drafts, null)),
    anchors: new ValueStore<SpecificationAnchors>(anchors),
  }));
  // What the provider reads (owner, permissions, composers, anchors) reaches the stores after it
  // renders; the components that read a changed value render again before the window paints.
  useLayoutEffect(() => {
    stores.selection.update((state) =>
      state.scope === scope ? state : withShown({ ...state, scope, scopeKey: shownKey }),
    );
  }, [stores, scope, shownKey]);
  useLayoutEffect(() => {
    stores.drafts.update((state) => (state.drafts === drafts ? state : draftsState(drafts, state)));
  }, [stores, drafts]);
  useLayoutEffect(() => {
    stores.anchors.set(anchors);
  }, [stores, anchors]);
  useEffect(
    () =>
      registry.observeReplaced((ids) => {
        stores.selection.update((state) => {
          const selection =
            state.selection?.kind === "draft" && ids.has(state.selection.id) ? null : state.selection;
          const sideChat = state.sideChat !== null && ids.has(state.sideChat.id) ? null : state.sideChat;
          return selection === state.selection && sideChat === state.sideChat
            ? state
            : withShown({ ...state, selection, sideChat });
        });
      }),
    [registry, stores],
  );

  // The specification a canvas design command waits to start in, until the window shows it (or
  // shows another one, which ends the wait), and the specification that was shown when it began.
  const pendingScreen = useRef<{ target: string; from: string | null; canvas: ScreenOnCanvas | null } | null>(
    null,
  );
  const startingDiscussions = useRef(new Set<string>());
  const sideChatRequest = useRef(0);
  const { add: addDraft, remove: removeDraft, posted, replyDraft } = drafts;
  const { reload: reloadAnchors } = anchors;
  // A composer that was never written in is forgotten once nothing shows it, as the native app does.
  // A mode or model choice does not keep it; text, attachments and retained selection context do.
  const discardIfEmpty = useCallback(
    (draftId: string): boolean => {
      const state = registry.peek(draftId);
      if (
        state !== undefined &&
        state.draft.conversation_id === null &&
        !state.submissionPending &&
        state.draft.title.trim() === "" &&
        state.projection.text.trim() === "" &&
        state.draft.body.trim() === "" &&
        state.draft.attachments.length === 0 &&
        state.draft.excerpt_replies.length === 0 &&
        state.draft.viewer_contexts.length === 0 &&
        state.pendingAttachments.length === 0 &&
        !state.posting
      ) {
        if (state.draft.scope === "Inline" || state.draft.side_chat_parent) {
          void releaseEmptyInlineDraft(draftId, state.draft.revision).catch((error: unknown) => {
            stores.list.update((options) => ({ ...options, creationFailure: describeFailure(error) }));
          });
        }
        return true;
      }
      return false;
    },
    [registry, stores],
  );

  // Only this owner's abandoned composers can be released. Never sweep other windows' drafts.
  useLayoutEffect(() => {
    const leaveOwner = () => {
      sideChatRequest.current += 1;
      const { selection, sideChat } = stores.selection.get();
      if (selection !== null && selection.owner !== shownKey) return;
      if (selection?.kind === "draft" && selection.open) discardIfEmpty(selection.id);
      if (sideChat) discardIfEmpty(sideChat.id);
    };
    window.addEventListener("pagehide", leaveOwner);
    return () => {
      window.removeEventListener("pagehide", leaveOwner);
      leaveOwner();
    };
  }, [shownKey, stores, discardIfEmpty]);

  const actions = useMemo<DiscussionActions>(() => {
    const changeSelection = (change: (selection: Selection | null) => Selection | null) => {
      stores.selection.update((state) => withShown({ ...state, selection: change(state.selection) }));
      // The side chat belongs to the open thread: another discussion, or the list, ends it (D17).
      if (sideChatOrphaned(stores.selection.get())) setSideChat(null);
    };
    const selectedDraftId = (): string | null => {
      const current = selectionOf(stores.selection.get().selection, shownKey);
      return current?.kind === "draft" ? current.id : null;
    };
    const forgetIfEmpty = (draftId: string) => {
      if (discardIfEmpty(draftId)) removeDraft(draftId);
    };
    /** Leaves the selected unposted discussion for `next`, forgetting it when it is empty. */
    const leaveDraft = (next: string | null) => {
      const selected = selectedDraftId();
      if (selected !== null && selected !== next) forgetIfEmpty(selected);
    };
    const openDraft = (id: string) => {
      if (shownKey === null || registry.isReplaced(id)) return;
      leaveDraft(id);
      changeSelection(() => ({ owner: shownKey, kind: "draft", id, open: true }));
      showPanel?.();
    };
    const openDiscussion = (id: string) => {
      if (shownKey === null) return;
      leaveDraft(null);
      changeSelection(() => ({ owner: shownKey, kind: "conversation", id, open: true }));
      // A project page shows its discussions itself.
      if (specificationId !== null) showPanel?.();
    };
    const openDiscussionIn = (targetSpecificationId: string, id: string) => {
      leaveDraft(null);
      // The selection is kept per specification, so it applies once the caller shows that specification.
      changeSelection(() => ({
        owner: ownerKey(specificationOwner(targetSpecificationId)),
        kind: "conversation",
        id,
        open: true,
      }));
      showPanel?.();
    };
    const revealAnchor = (id: string, anchor: DiscussionAnchor | undefined) => {
      const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
      if (specificationId === null || attachment?.kind !== "attached") return;
      openDocument?.(specificationId, attachment.path);
      stores.selection.update((state) => ({
        ...state,
        reveal: { conversationId: id, path: attachment.path, serial: state.revealSerial + 1 },
        revealSerial: state.revealSerial + 1,
      }));
    };
    const showInDocument = (conversationId: string) => {
      revealAnchor(conversationId, stores.anchors.get().anchors.get(conversationId));
    };
    const setCreationFailure = (failure: string | null) => {
      stores.list.update((options) =>
        options.creationFailure === failure ? options : { ...options, creationFailure: failure },
      );
    };
    /**
     * Starts an unposted discussion of the shown specification; `screen` prefills `/design`,
     * with the target canvas when it names one.
     */
    const startDiscussion = (screen: { canvas: ScreenOnCanvas | null } | null) => {
      if (specificationId === null || startingDiscussions.current.has(specificationId)) return;
      const starting = startingDiscussions.current;
      starting.add(specificationId);
      setCreationFailure(null);
      void startNewDiscussion(specificationOwner(specificationId))
        .then(async (composer) => {
          if (composer.kind === "ready") {
            if (registry.isReplaced(composer.draft.id)) return;
            const session = registry.session(composer.draft);
            await session.reopen(composer.draft);
            if (registry.isReplaced(composer.draft.id)) return;
            if (screen !== null) session.requestScreen(screen.canvas, composer.draft);
            addDraft(composer.draft);
            openDraft(composer.draft.id);
          } else {
            setCreationFailure(composer.failure);
          }
        })
        .finally(() => {
          starting.delete(specificationId);
        });
    };
    /** Shows `next` as the side chat (or none); the one it replaces is forgotten when it is an empty draft. */
    const setSideChat = (next: { parentId: string; id: string } | null) => {
      sideChatRequest.current += 1;
      const previous = stores.selection.get().sideChat;
      if (previous?.parentId === next?.parentId && previous?.id === next?.id) return;
      stores.selection.update((state) => ({ ...state, sideChat: next }));
      if (previous !== null && previous.id !== next?.id) {
        const unposted = stores.drafts
          .get()
          .drafts.drafts.some((draft) => draft.id === previous.id && draft.conversation_id === null);
        if (unposted) forgetIfEmpty(previous.id);
      }
    };
    const adoptPosted = (draftId: string, receipt: SubmitReceipt) => {
      posted(draftId, receipt.conversation_id);
      reloadAnchors();
      // A side chat shown follows the discussion its composer became.
      stores.selection.update((state) =>
        state.sideChat?.id === draftId
          ? { ...state, sideChat: { ...state.sideChat, id: receipt.conversation_id } }
          : state,
      );
      if (shownKey === null || selectedDraftId() !== draftId) return;
      // The panel follows the discussion the composer became.
      changeSelection((existing) =>
        existing === null ? existing : { ...existing, kind: "conversation", id: receipt.conversation_id },
      );
    };
    return {
      setShowResolved: (shown) => {
        stores.list.update((options) =>
          options.showResolved === shown ? options : { ...options, showResolved: shown },
        );
      },
      setSideChatsCollapsed: (discussionId, collapsed) => {
        stores.list.update((options) => {
          if (options.collapsedSideChats.has(discussionId) === collapsed) return options;
          const next = new Set(options.collapsedSideChats);
          if (collapsed) next.add(discussionId);
          else next.delete(discussionId);
          return { ...options, collapsedSideChats: next };
        });
      },
      select: (id) => {
        leaveDraft(null);
        changeSelection(() =>
          id === null || shownKey === null
            ? null
            : { owner: shownKey, kind: "conversation", id, open: false },
        );
      },
      showList: () => {
        leaveDraft(null);
        changeSelection((existing) => (existing === null ? existing : { ...existing, open: false }));
      },
      selectAtPassage: (id) => {
        openDiscussion(id);
        showInDocument(id);
      },
      selectDraft: (id) => {
        if (shownKey === null) return;
        leaveDraft(id);
        changeSelection(() => ({ owner: shownKey, kind: "draft", id, open: false }));
      },
      openDraft,
      openDiscussion,
      openDiscussionIn,
      openProjectDiscussion: (projectId, id) => {
        leaveDraft(null);
        changeSelection(() => ({
          owner: ownerKey(projectOwner(projectId)),
          kind: "conversation",
          id,
          open: true,
        }));
      },
      openCreatedSpecification:
        openDocument === undefined || openSpecification === undefined
          ? null
          : (targetSpecificationId, id, path) => {
              leaveDraft(null);
              changeSelection(() => ({
                owner: ownerKey(specificationOwner(targetSpecificationId)),
                kind: "conversation",
                id,
                open: true,
              }));
              showPanel?.();
              if (path === null) openSpecification(targetSpecificationId);
              else openDocument(targetSpecificationId, path);
            },
      newDiscussion: () => {
        startDiscussion(null);
      },
      designScreen: (target, canvas = null) => {
        if (target === specificationId) {
          startDiscussion({ canvas });
        } else if (openSpecification !== undefined) {
          // The composer is made once the window shows that specification (the effect below).
          pendingScreen.current = { target, from: specificationId, canvas };
          try {
            openSpecification(target);
          } catch (error) {
            // Not opened: no composer may appear later when that specification is shown.
            pendingScreen.current = null;
            throw error;
          }
        }
      },
      dismissCreationFailure: () => {
        setCreationFailure(null);
      },
      adoptPosted,
      beginInlineDraft: (draft, anchor) => {
        addDraft(draft, anchor ?? undefined);
      },
      forgetEmptyDraft: (draftId) => {
        if (selectedDraftId() !== draftId) forgetIfEmpty(draftId);
      },
      beginReattach: (request) => {
        stores.selection.update((state) => ({ ...state, reattach: request }));
      },
      cancelReattach: (expected) => {
        stores.selection.update((state) => {
          if (state.reattach === null || (expected !== undefined && state.reattach !== expected))
            return state;
          return { ...state, reattach: null };
        });
      },
      showInDocument,
      showDraftInDocument: (draftId) => {
        revealAnchor(draftId, stores.drafts.get().drafts.anchors.get(draftId));
      },
      revealed: (serial) => {
        stores.selection.update((state) =>
          state.reveal?.serial === serial ? { ...state, reveal: null } : state,
        );
      },
      openFork: (sourceId, { conversation_id: id, draft }) => {
        const { threadOpen, selectedId } = stores.selection.get().shown;
        if (!threadOpen || selectedId !== sourceId) return false;
        addDraft(draft);
        openDiscussion(id);
        return true;
      },
      startSideChat: async (parentId, messageId, excerpt) => {
        const { shown, scopeKey } = stores.selection.get();
        if (scopeKey !== shownKey) return;
        const request = ++sideChatRequest.current;
        const draft = await startSideChatDraft(parentId, messageId, excerpt);
        if (registry.isReplaced(draft.id)) return;
        // A detached window has no list selection. A change to the shown thread, leaving the
        // owner or choosing a different side chat all retire this particular request.
        if (request !== sideChatRequest.current || shown !== stores.selection.get().shown) {
          await releaseEmptyInlineDraft(draft.id, draft.revision);
          return;
        }
        addDraft(draft);
        // The store learns of the composer now, so the side chat shown next is found as an unposted one
        // and not read as a discussion; the provider confirms it when it renders.
        stores.drafts.update((state) =>
          state.drafts.drafts.some((known) => known.id === draft.id)
            ? state
            : draftsState({ ...state.drafts, drafts: [draft, ...state.drafts.drafts] }, state),
        );
        setSideChat({ parentId, id: draft.id });
      },
      showSideChat: (parentId, id) => {
        setSideChat({ parentId, id });
      },
      closeSideChat: (parentId) => {
        if (stores.selection.get().sideChat?.parentId === parentId) setSideChat(null);
      },
      openSideChat: (id, origin) => {
        if (origin.parent_title === null) {
          const unposted = stores.drafts.get().unposted.some((draft) => draft.id === id);
          if (unposted) openDraft(id);
          else openDiscussion(id);
          return;
        }
        openDiscussion(origin.conversation_id);
        setSideChat({ parentId: origin.conversation_id, id });
      },
      insertInOpenComposer: async (insertion) => {
        const { threadOpen, selectedDraftId, selectedId } = stores.selection.get().shown;
        let draft: Draft | undefined;
        if (threadOpen && selectedDraftId !== null) {
          draft = stores.drafts.get().drafts.drafts.find((candidate) => candidate.id === selectedDraftId);
        } else if (threadOpen && selectedId !== null) {
          draft = await replyDraft(selectedId);
        }
        if (draft === undefined) throw new Error("No discussion is open.");
        const session = registry.session(draft);
        const projection = session.getProjection();
        const separator = projection.text === "" || /\s$/u.test(projection.text) ? "" : " ";
        session.setProjection(joinProjections(projection, separator, insertion));
      },
    };
  }, [
    stores,
    shownKey,
    specificationId,
    registry,
    addDraft,
    removeDraft,
    discardIfEmpty,
    posted,
    replyDraft,
    reloadAnchors,
    openDocument,
    openSpecification,
    showPanel,
  ]);

  // An unposted composer whose first message the core recorded becomes its discussion, wherever
  // it was shown and even when its view is gone.
  const draftList = drafts.drafts;
  const { adoptPosted } = actions;
  useEffect(
    () =>
      registry.observePosted((draftId, receipt) => {
        if (draftList.some((draft) => draft.id === draftId && draft.conversation_id === null)) {
          adoptPosted(draftId, receipt);
        }
      }),
    [registry, draftList, adoptPosted],
  );

  // Showing another owner (navigating away) ends the side chat too, so coming back does not show it
  // again (D17).
  const { closeSideChat } = actions;
  useLayoutEffect(() => {
    const state = stores.selection.get();
    if (state.sideChat !== null && sideChatOrphaned(state)) closeSideChat(state.sideChat.parentId);
  }, [stores, scope, closeSideChat]);

  const { designScreen } = actions;
  useEffect(() => {
    const pending = pendingScreen.current;
    if (pending === null) return;
    if (pending.target === specificationId) {
      pendingScreen.current = null;
      designScreen(pending.target, pending.canvas);
    } else if (pending.from !== specificationId) {
      // The window went somewhere else (or the target did not open): the request is not wanted any more.
      pendingScreen.current = null;
    }
  }, [specificationId, designScreen]);
  const value = useMemo<DiscussionsContextValue>(() => ({ stores, actions }), [stores, actions]);
  return (
    <DiscussionsContext.Provider value={value}>
      <ReviewNavigationProvider openDocument={openDocument} openDiscussion={actions.openDiscussionIn}>
        {children}
      </ReviewNavigationProvider>
    </DiscussionsContext.Provider>
  );
}

function useDiscussionsContext(): DiscussionsContextValue {
  const value = useContext(DiscussionsContext);
  if (value === null) {
    throw new Error("The discussions state needs a DiscussionsProvider");
  }
  return value;
}

/** What changes the discussions state; renders again only when the shown owner changes. */
export function useDiscussionActions(): DiscussionActions {
  return useDiscussionsContext().actions;
}

/** Whose discussions are shown and what the person may do with them. */
export function useDiscussionScope(): DiscussionScope {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, (state) => state.scope);
}

/** The shown owner's selection; renders again only when it changes. */
export function useDiscussionSelection(): DiscussionSelection {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, (state) => state.shown);
}

/** The discussion or unposted composer whose thread the panel shows, or `null` while it shows the list. */
export function useOpenDiscussionId(): string | null {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, ({ shown }) =>
    shown.threadOpen ? (shown.selectedDraftId ?? shown.selectedId) : null,
  );
}

/**
 * The side chat shown beside discussion `parentId`'s thread (a discussion's id, or an unposted side
 * chat's draft id), or `null`; renders again only when that changes.
 */
export function useSideChatId(parentId: string | null): string | null {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, ({ sideChat }) =>
    sideChat !== null && sideChat.parentId === parentId ? sideChat.id : null,
  );
}

/** The inline discussion waiting for the reader to pick its new passage, if any. */
export function useReattachRequest(): ReattachRequest | null {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, (state) => state.reattach);
}

/** The passage the reader is asked to bring into view, if any. */
export function useRevealRequest(): RevealRequest | null {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.selection, (state) => state.reveal);
}

/** What the Discussions panel's list shows besides the discussions. */
export function useDiscussionListOptions(): DiscussionListOptions {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.list, (options) => options);
}

/** The owner's composers; renders again whenever any of them is added, posted or forgotten. */
export function useOwnerDrafts(): DiscussionDrafts {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.drafts, (state) => state.drafts);
}

/** The owner's unposted discussions; renders again only when they change, not for reply composers. */
export function useUnpostedDrafts(): ReadonlyArray<Draft> {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.drafts, (state) => state.unposted);
}

/** The unposted inline composers' anchors, by draft id. */
export function useDraftAnchors(): ReadonlyMap<string, DiscussionAnchor> {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.drafts, (state) => state.drafts.anchors);
}

/** Why the owner's saved composers could not be read, if they could not. */
export function useDraftsFailure(): string | null {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.drafts, (state) => state.drafts.failure);
}

/** The specification's inline discussions with their current attachment. */
export function useDiscussionAnchors(): SpecificationAnchors {
  const { stores } = useDiscussionsContext();
  return useStoreValue(stores.anchors, (anchors) => anchors);
}

/**
 * The whole discussions state. It renders again on every change of any store, so prefer the
 * focused hooks above; this serves components that show most of it.
 */
export function useDiscussions(): DiscussionsState {
  const scope = useDiscussionScope();
  const selection = useDiscussionSelection();
  const listOptions = useDiscussionListOptions();
  const actions = useDiscussionActions();
  const anchors = useDiscussionAnchors();
  const drafts = useOwnerDrafts();
  const reattach = useReattachRequest();
  const reveal = useRevealRequest();
  return useMemo(
    () => ({ ...scope, ...selection, ...listOptions, ...actions, anchors, drafts, reattach, reveal }),
    [scope, selection, listOptions, actions, anchors, drafts, reattach, reveal],
  );
}
