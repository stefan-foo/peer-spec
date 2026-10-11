import {
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import type { DiscussionAnchor, DiscussionOwner, Draft, SubmitReceipt } from "../../generated/bindings";
import { ownerKey, projectOwner, specificationOwner, startNewDiscussion } from "../../ipc/composer";
import { canComment, canDeleteDiscussions } from "../collaboration/collaborationModel";
import { useSharing } from "../collaboration/useSharing";
import { QuestionSessionsProvider } from "../agent/QuestionSessions";
import { ReviewNavigationProvider } from "../review/ReviewNavigation";
import { AgentModelsProvider } from "../composer/AgentModels";
import { ComposerSessionsProvider, useComposerRegistry } from "../composer/ComposerSessions";
import { type DiscussionDrafts, useDiscussionDrafts } from "../composer/useDiscussionDrafts";
import { attachmentOf } from "./discussionModel";
import { type SpecificationAnchors, useSpecificationAnchors } from "./useSpecificationAnchors";
import { useProjectJoined } from "./useProjectJoined";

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

/** What the Discussions panel, the project page, the reader's markers and the toolbar share. */
export interface DiscussionsState {
  /** Whose discussions are shown: the shown specification, the shown project page, or `null`. */
  owner: DiscussionOwner | null;
  /** The specification whose discussions are shown, or `null` when none is selected. */
  specificationId: string | null;
  /** The list shows the Resolved group after Needs you and Open. */
  showResolved: boolean;
  setShowResolved: (shown: boolean) => void;
  /** The selected discussion of the owner; kept while the panel shows the list. */
  selectedId: string | null;
  /** Selects a discussion in the list without opening its thread (the arrow keys). */
  select: (id: string | null) => void;
  /** The panel shows the selected discussion's thread (or unposted composer) instead of the list. */
  threadOpen: boolean;
  /** Back to the list; the selection stays, so the list shows the row the thread was. */
  showList: () => void;
  /**
   * Opens an attached inline discussion's thread in the panel and brings its passage into view:
   * the document it is in is shown and scrolled to the passage.
   */
  selectAtPassage: (id: string) => void;
  /**
   * Whether the person may post in the shown specification's discussions: always, except as a
   * Viewer of a joined specification (the core reports the role; composers are not drawn then).
   */
  canComment: boolean;
  /**
   * Whether Delete is offered for the shown specification's or project's discussions: not in a
   * joined specification or project, whose discussions only the host deletes.
   */
  canDelete: boolean;
  /** The selected unposted discussion (a composer that has not posted its first message), or `null`. */
  selectedDraftId: string | null;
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
  /** The inline discussions of the specification with their current attachment. */
  anchors: SpecificationAnchors;
  /** The composers of the owner: unposted discussions and the reply composers of posted ones. */
  drafts: DiscussionDrafts;
  /** Starts an unposted specification-wide discussion and opens its composer in the panel. */
  newDiscussion: () => void;
  /** Why a new discussion could not be started. */
  creationFailure: string | null;
  dismissCreationFailure: () => void;
  /** An unposted composer posted its first message: the discussion it became replaces it everywhere. */
  adoptPosted: (draftId: string, receipt: SubmitReceipt) => void;
  /** An unposted inline discussion was just started on a target in the reader: keeps its composer. */
  beginInlineDraft: (draft: Draft, anchor: DiscussionAnchor | null) => void;
  /** Forgets an unposted discussion nothing was written in, unless the panel shows it. */
  forgetEmptyDraft: (draftId: string) => void;
  reattach: ReattachRequest | null;
  beginReattach: (request: ReattachRequest) => void;
  cancelReattach: () => void;
  /** Shows the document an attached inline discussion is on and brings its passage into view. */
  showInDocument: (conversationId: string) => void;
  /** The same for an unposted inline discussion. */
  showDraftInDocument: (draftId: string) => void;
  reveal: RevealRequest | null;
  /** The reader focused the requested marker. */
  revealed: (serial: number) => void;
}

const DiscussionsContext = createContext<DiscussionsState | null>(null);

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

type Selection = {
  /** The owner the selection belongs to (its `ownerKey`). */
  owner: string;
  kind: "conversation" | "draft";
  id: string;
  /** The panel shows its thread or composer, not the list. */
  open: boolean;
};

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
  const [showResolved, setShowResolved] = useState(false);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [reattach, setReattach] = useState<ReattachRequest | null>(null);
  const [reveal, setReveal] = useState<RevealRequest | null>(null);
  const [creationFailure, setCreationFailure] = useState<string | null>(null);
  const revealSerial = useRef(0);
  const specificationId =
    owner !== null && "Specification" in owner ? owner.Specification.specification_id : null;
  const shownKey = owner === null ? null : ownerKey(owner);
  const anchors = useSpecificationAnchors(specificationId);
  const replica = useSharing(specificationId).sharing?.replica ?? null;
  const mayComment = canComment(replica);
  const projectJoined = useProjectJoined(owner);
  const mayDelete = canDeleteDiscussions(replica) && projectJoined === false;
  const drafts = useDiscussionDrafts(owner);
  const registry = useComposerRegistry();

  const current = selection !== null && selection.owner === shownKey ? selection : null;
  const selectedId = current?.kind === "conversation" ? current.id : null;
  const selectedDraftId = current?.kind === "draft" ? current.id : null;
  const threadOpen = current?.open === true;

  // A composer that was never written in is forgotten once nothing shows it, as the native app does.
  const { remove: removeDraft } = drafts;
  const discardIfEmpty = useCallback(
    (draftId: string) => {
      const state = registry.peek(draftId);
      if (state !== undefined && state.projection.text.trim() === "" && !state.unsaved && !state.posting) {
        removeDraft(draftId);
      }
    },
    [registry, removeDraft],
  );
  /** Leaves the selected unposted discussion for `next`, forgetting it when it is empty. */
  const leaveDraft = useCallback(
    (next: string | null) => {
      if (selectedDraftId !== null && selectedDraftId !== next) discardIfEmpty(selectedDraftId);
    },
    [selectedDraftId, discardIfEmpty],
  );
  const forgetEmptyDraft = useCallback(
    (draftId: string) => {
      if (selectedDraftId !== draftId) discardIfEmpty(draftId);
    },
    [selectedDraftId, discardIfEmpty],
  );

  const select = useCallback(
    (id: string | null) => {
      leaveDraft(null);
      setSelection(
        id === null || shownKey === null ? null : { owner: shownKey, kind: "conversation", id, open: false },
      );
    },
    [shownKey, leaveDraft],
  );
  const selectDraft = useCallback(
    (id: string) => {
      if (shownKey === null) return;
      leaveDraft(id);
      setSelection({ owner: shownKey, kind: "draft", id, open: false });
    },
    [shownKey, leaveDraft],
  );
  const openDraft = useCallback(
    (id: string) => {
      if (shownKey === null) return;
      leaveDraft(id);
      setSelection({ owner: shownKey, kind: "draft", id, open: true });
      showPanel?.();
    },
    [shownKey, leaveDraft, showPanel],
  );
  const showList = useCallback(() => {
    setSelection((existing) => (existing === null ? existing : { ...existing, open: false }));
  }, []);
  const openDiscussion = useCallback(
    (id: string) => {
      if (shownKey === null) return;
      leaveDraft(null);
      setSelection({ owner: shownKey, kind: "conversation", id, open: true });
      showPanel?.();
    },
    [shownKey, leaveDraft, showPanel],
  );
  const openDiscussionIn = useCallback(
    (targetSpecificationId: string, id: string) => {
      leaveDraft(null);
      // The selection is kept per specification, so it applies once the caller shows that specification.
      setSelection({
        owner: ownerKey(specificationOwner(targetSpecificationId)),
        kind: "conversation",
        id,
        open: true,
      });
      showPanel?.();
    },
    [leaveDraft, showPanel],
  );
  const openProjectDiscussion = useCallback(
    (projectId: string, id: string) => {
      leaveDraft(null);
      setSelection({ owner: ownerKey(projectOwner(projectId)), kind: "conversation", id, open: true });
    },
    [leaveDraft],
  );
  const showCreatedSpecification = useCallback(
    (targetSpecificationId: string, id: string, path: string | null) => {
      if (openDocument === undefined || openSpecification === undefined) return;
      leaveDraft(null);
      setSelection({
        owner: ownerKey(specificationOwner(targetSpecificationId)),
        kind: "conversation",
        id,
        open: true,
      });
      showPanel?.();
      if (path === null) openSpecification(targetSpecificationId);
      else openDocument(targetSpecificationId, path);
    },
    [openDocument, openSpecification, leaveDraft, showPanel],
  );
  const openCreatedSpecification =
    openDocument === undefined || openSpecification === undefined ? null : showCreatedSpecification;

  const { add: addDraft } = drafts;
  const beginInlineDraft = useCallback(
    (draft: Draft, anchor: DiscussionAnchor | null) => {
      addDraft(draft, anchor ?? undefined);
    },
    [addDraft],
  );

  const newDiscussion = useCallback(() => {
    if (specificationId === null) return;
    setCreationFailure(null);
    void startNewDiscussion(specificationOwner(specificationId)).then((composer) => {
      if (composer.kind === "ready") {
        addDraft(composer.draft);
        openDraft(composer.draft.id);
      } else {
        setCreationFailure(composer.failure);
      }
    });
  }, [specificationId, addDraft, openDraft]);

  const { posted } = drafts;
  const { reload: reloadAnchors } = anchors;
  const adoptPosted = useCallback(
    (draftId: string, receipt: SubmitReceipt) => {
      posted(draftId, receipt.conversation_id);
      reloadAnchors();
      if (shownKey === null || selectedDraftId !== draftId) return;
      // The panel follows the discussion the composer became.
      setSelection((existing) =>
        existing === null ? existing : { ...existing, kind: "conversation", id: receipt.conversation_id },
      );
    },
    [posted, reloadAnchors, shownKey, selectedDraftId],
  );

  // An unposted composer whose first message the core recorded becomes its discussion, wherever
  // it was shown and even when its view is gone.
  const draftList = drafts.drafts;
  useEffect(
    () =>
      registry.observePosted((draftId, receipt) => {
        if (draftList.some((draft) => draft.id === draftId && draft.conversation_id === null)) {
          adoptPosted(draftId, receipt);
        }
      }),
    [registry, draftList, adoptPosted],
  );

  const beginReattach = useCallback((request: ReattachRequest) => {
    setReattach(request);
  }, []);
  const cancelReattach = useCallback(() => {
    setReattach(null);
  }, []);
  const dismissCreationFailure = useCallback(() => {
    setCreationFailure(null);
  }, []);
  const revealAnchor = useCallback(
    (id: string, anchor: DiscussionAnchor | undefined) => {
      const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
      if (specificationId === null || attachment?.kind !== "attached") return;
      openDocument?.(specificationId, attachment.path);
      setReveal({ conversationId: id, path: attachment.path, serial: ++revealSerial.current });
    },
    [specificationId, openDocument],
  );
  const showInDocument = useCallback(
    (conversationId: string) => {
      revealAnchor(conversationId, anchors.anchors.get(conversationId));
    },
    [anchors.anchors, revealAnchor],
  );
  const selectAtPassage = useCallback(
    (id: string) => {
      openDiscussion(id);
      showInDocument(id);
    },
    [openDiscussion, showInDocument],
  );
  const draftAnchors = drafts.anchors;
  const showDraftInDocument = useCallback(
    (draftId: string) => {
      revealAnchor(draftId, draftAnchors.get(draftId));
    },
    [draftAnchors, revealAnchor],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((existing) => (existing?.serial === serial ? null : existing));
  }, []);

  const value = useMemo<DiscussionsState>(
    () => ({
      owner,
      specificationId,
      showResolved,
      setShowResolved,
      selectedId,
      select,
      threadOpen,
      showList,
      selectAtPassage,
      canComment: mayComment,
      canDelete: mayDelete,
      selectedDraftId,
      selectDraft,
      openDraft,
      openDiscussion,
      openDiscussionIn,
      openProjectDiscussion,
      openCreatedSpecification,
      anchors,
      drafts,
      newDiscussion,
      creationFailure,
      dismissCreationFailure,
      adoptPosted,
      beginInlineDraft,
      forgetEmptyDraft,
      reattach,
      beginReattach,
      cancelReattach,
      showInDocument,
      showDraftInDocument,
      reveal,
      revealed,
    }),
    [
      owner,
      specificationId,
      showResolved,
      selectedId,
      select,
      threadOpen,
      showList,
      selectAtPassage,
      mayComment,
      mayDelete,
      selectedDraftId,
      selectDraft,
      openDraft,
      openDiscussion,
      openDiscussionIn,
      openProjectDiscussion,
      openCreatedSpecification,
      anchors,
      drafts,
      newDiscussion,
      creationFailure,
      dismissCreationFailure,
      adoptPosted,
      beginInlineDraft,
      forgetEmptyDraft,
      reattach,
      beginReattach,
      cancelReattach,
      showInDocument,
      showDraftInDocument,
      reveal,
      revealed,
    ],
  );
  return (
    <DiscussionsContext.Provider value={value}>
      <ReviewNavigationProvider openDocument={openDocument} openDiscussion={openDiscussionIn}>
        {children}
      </ReviewNavigationProvider>
    </DiscussionsContext.Provider>
  );
}

/** The shared discussions state; use inside a {@link DiscussionsProvider}. */
export function useDiscussions(): DiscussionsState {
  const state = useContext(DiscussionsContext);
  if (state === null) {
    throw new Error("useDiscussions needs a DiscussionsProvider");
  }
  return state;
}
