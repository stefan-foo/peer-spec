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
import {
  type SpecificationView,
  type SpecificationViews,
  toggledView,
  viewOf,
  withView,
} from "./discussionsViewModel";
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

/** The inline discussion whose card is open at its block in a document. */
export interface OpenInline {
  conversationId: string;
  /** The document the card hangs in. */
  path: string;
}

/** The unposted inline discussion whose composer card is open at its block in a document. */
export interface OpenInlineDraft {
  draftId: string;
  /** The document the card hangs in. */
  path: string;
}

/** What the Discussions view, the project page, the reader's markers and the toolbar share. */
export interface DiscussionsState {
  /** Whose discussions are shown: the shown specification, the shown project page, or `null`. */
  owner: DiscussionOwner | null;
  /** The specification whose discussions are shown, or `null` when none is selected. */
  specificationId: string | null;
  /** The view of the shown specification, Document or Discussions; Document while none is shown. */
  view: SpecificationView;
  /** Shows a view of the shown specification; the other keeps its state (reading position, selection). */
  showView: (view: SpecificationView) => void;
  /** Shows a view of any specification, for example Document of the one the sidebar just selected. */
  showViewOf: (specificationId: string, view: SpecificationView) => void;
  /** Switches the shown specification to its other view (Ctrl+Shift+D, the Discussions tab). */
  toggleView: () => void;
  /** The list shows the Resolved group after Needs you and Open. */
  showResolved: boolean;
  setShowResolved: (shown: boolean) => void;
  /** The selected discussion of this specification; kept while Document is shown. */
  selectedId: string | null;
  select: (id: string | null) => void;
  /**
   * Selects an attached inline discussion and shows it where it belongs: Document opens its
   * document, scrolls to the passage and opens its card there.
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
  /** The open unposted discussion (a composer that has not posted its first message), or `null`. */
  selectedDraftId: string | null;
  selectDraft: (id: string) => void;
  /** Shows the Discussions view with a discussion selected. */
  openDiscussion: (id: string) => void;
  /** The same for a discussion of any specification, which the caller shows (a notification names it). */
  openDiscussionIn: (specificationId: string, id: string) => void;
  /** Selects a project discussion, which its project page shows once the caller shows that project. */
  openProjectDiscussion: (projectId: string, id: string) => void;
  /**
   * After Create specification (REQ-081.3): selects the new specification at `path` in Document
   * (or its Discussions view when `path` is `null`), with the discussion that moved into it
   * selected in its list. `null` where the window cannot select a specification (a discussion's
   * own window).
   */
  openCreatedSpecification:
    ((specificationId: string, conversationId: string, path: string | null) => void) | null;
  /** The inline discussions of the specification with their current attachment. */
  anchors: SpecificationAnchors;
  /** The composers of the owner: unposted discussions and the reply composers of posted ones. */
  drafts: DiscussionDrafts;
  /** Starts an unposted specification-wide discussion and opens its composer in the Discussions view. */
  newDiscussion: () => void;
  /** Why a new discussion could not be started. */
  creationFailure: string | null;
  dismissCreationFailure: () => void;
  /** An unposted composer posted its first message: the discussion it became replaces it everywhere. */
  adoptPosted: (draftId: string, receipt: SubmitReceipt) => void;
  /** The inline discussion whose card is open in the reader, or `null`. The view's selection is separate. */
  inline: OpenInline | null;
  /** Opens the card of an inline discussion at its block; another open card is replaced. */
  openInline: (conversationId: string, path: string) => void;
  closeInline: () => void;
  /** The unposted inline discussion whose composer card is open in the reader, or `null`. */
  inlineDraft: OpenInlineDraft | null;
  /** Opens the composer card of an unposted inline discussion at its block. */
  openInlineDraft: (draftId: string, path: string) => void;
  /** An unposted inline discussion was just started on a block: shows its composer card there. */
  beginInlineDraft: (draft: Draft, anchor: DiscussionAnchor | null, path: string) => void;
  closeInlineDraft: () => void;
  /** The width the person gave the inline card, kept for the window's lifetime; `null` is the default. */
  inlineCardWidth: number | null;
  setInlineCardWidth: (width: number) => void;
  reattach: ReattachRequest | null;
  beginReattach: (request: ReattachRequest) => void;
  cancelReattach: () => void;
  /** Shows Document at the document an attached inline discussion is on, with its card open. */
  showInDocument: (conversationId: string) => void;
  /** The same for an unposted inline discussion: opens its document and its composer card at the block. */
  showDraftInDocument: (draftId: string) => void;
  reveal: RevealRequest | null;
  /** The reader focused the requested marker. */
  revealed: (serial: number) => void;
}

const DiscussionsContext = createContext<DiscussionsState | null>(null);

/**
 * Presentation state of the discussions of the shown specification or project page (`owner`); a
 * project has no document, so only its selected discussion and composers apply. For a
 * specification: which of its two views is
 * shown (each specification keeps the one it was left in), whether the list shows Resolved, the
 * selected discussion or unposted composer, the inline card open in the reader (a discussion of
 * its own, apart from the view's selection), a pending reattachment and a request to reveal a
 * passage. It stays in memory for the window's lifetime, so navigation keeps
 * what was chosen, and so do the composers' unsent text (the composer sessions). It reads the
 * specification's inline anchors once for the list and the reader's markers, and its saved
 * composers for the unposted discussions that survive a restart. `openDocument` selects a
 * document in the app, for Show in document.
 */
export function DiscussionsProvider(props: {
  /** Kept stable while it names the same owner. */
  owner: DiscussionOwner | null;
  openDocument?: (specificationId: string, path: string) => void;
  /** Selects a specification without a document (the main window only). */
  openSpecification?: (specificationId: string) => void;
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
};

function DiscussionsStateProvider({
  owner,
  openDocument,
  openSpecification,
  children,
}: {
  owner: DiscussionOwner | null;
  openDocument?: (specificationId: string, path: string) => void;
  openSpecification?: (specificationId: string) => void;
  children: ReactNode;
}) {
  const [views, setViews] = useState<SpecificationViews>(() => new Map());
  const [showResolved, setShowResolved] = useState(false);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [reattach, setReattach] = useState<ReattachRequest | null>(null);
  const [reveal, setReveal] = useState<RevealRequest | null>(null);
  const [openCard, setOpenCard] = useState<(OpenInline & { specificationId: string }) | null>(null);
  const [openDraftCard, setOpenDraftCard] = useState<(OpenInlineDraft & { specificationId: string }) | null>(
    null,
  );
  const [inlineCardWidth, setInlineCardWidth] = useState<number | null>(null);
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
  const view = viewOf(views, specificationId);
  const showViewOf = useCallback((target: string, next: SpecificationView) => {
    setViews((existing) => withView(existing, target, next));
  }, []);
  const showView = useCallback(
    (next: SpecificationView) => {
      if (specificationId !== null) showViewOf(specificationId, next);
    },
    [specificationId, showViewOf],
  );
  const toggleView = useCallback(() => {
    if (specificationId !== null) showViewOf(specificationId, toggledView(view));
  }, [specificationId, view, showViewOf]);
  const inlineDraft = useMemo<OpenInlineDraft | null>(
    () =>
      openDraftCard !== null && openDraftCard.specificationId === specificationId
        ? { draftId: openDraftCard.draftId, path: openDraftCard.path }
        : null,
    [openDraftCard, specificationId],
  );
  const inline = useMemo<OpenInline | null>(
    () =>
      openCard !== null && openCard.specificationId === specificationId
        ? { conversationId: openCard.conversationId, path: openCard.path }
        : null,
    [openCard, specificationId],
  );

  // A composer that was never written in is forgotten once nothing shows it, as the native app does.
  const { remove: removeDraft } = drafts;
  const discardIfEmpty = useCallback(
    (draftId: string, shownElsewhere: boolean) => {
      if (shownElsewhere) return;
      const state = registry.peek(draftId);
      if (state !== undefined && state.projection.text.trim() === "" && !state.unsaved && !state.posting) {
        removeDraft(draftId);
      }
    },
    [registry, removeDraft],
  );

  const select = useCallback(
    (id: string | null) => {
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      setSelection(id === null || shownKey === null ? null : { owner: shownKey, kind: "conversation", id });
    },
    [shownKey, selectedDraftId, inlineDraft, discardIfEmpty],
  );
  const selectDraft = useCallback(
    (id: string) => {
      if (shownKey === null) return;
      if (selectedDraftId !== null && selectedDraftId !== id) {
        discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      }
      setSelection({ owner: shownKey, kind: "draft", id });
    },
    [shownKey, selectedDraftId, inlineDraft, discardIfEmpty],
  );
  const openDiscussion = useCallback(
    (id: string) => {
      if (shownKey === null) return;
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      setSelection({ owner: shownKey, kind: "conversation", id });
      if (specificationId !== null) showViewOf(specificationId, "discussions");
    },
    [shownKey, specificationId, selectedDraftId, inlineDraft, discardIfEmpty, showViewOf],
  );
  const openDiscussionIn = useCallback(
    (targetSpecificationId: string, id: string) => {
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      // The selection is kept per specification, so it applies once the caller shows that specification.
      setSelection({ owner: ownerKey(specificationOwner(targetSpecificationId)), kind: "conversation", id });
      showViewOf(targetSpecificationId, "discussions");
    },
    [selectedDraftId, inlineDraft, discardIfEmpty, showViewOf],
  );
  const openProjectDiscussion = useCallback(
    (projectId: string, id: string) => {
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      setSelection({ owner: ownerKey(projectOwner(projectId)), kind: "conversation", id });
    },
    [selectedDraftId, inlineDraft, discardIfEmpty],
  );
  const showCreatedSpecification = useCallback(
    (targetSpecificationId: string, id: string, path: string | null) => {
      if (openDocument === undefined || openSpecification === undefined) return;
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      setSelection({ owner: ownerKey(specificationOwner(targetSpecificationId)), kind: "conversation", id });
      if (path === null) {
        showViewOf(targetSpecificationId, "discussions");
        openSpecification(targetSpecificationId);
      } else {
        showViewOf(targetSpecificationId, "document");
        openDocument(targetSpecificationId, path);
      }
    },
    [openDocument, openSpecification, selectedDraftId, inlineDraft, discardIfEmpty, showViewOf],
  );
  const openCreatedSpecification =
    openDocument === undefined || openSpecification === undefined ? null : showCreatedSpecification;

  const closeInlineDraft = useCallback(() => {
    if (inlineDraft !== null) discardIfEmpty(inlineDraft.draftId, selectedDraftId === inlineDraft.draftId);
    setOpenDraftCard(null);
  }, [inlineDraft, selectedDraftId, discardIfEmpty]);
  const openInline = useCallback(
    (conversationId: string, path: string) => {
      if (specificationId === null) return;
      if (inlineDraft !== null) discardIfEmpty(inlineDraft.draftId, selectedDraftId === inlineDraft.draftId);
      setOpenDraftCard(null);
      setOpenCard({ specificationId, conversationId, path });
    },
    [specificationId, inlineDraft, selectedDraftId, discardIfEmpty],
  );
  const closeInline = useCallback(() => {
    setOpenCard(null);
  }, []);
  const openInlineDraft = useCallback(
    (draftId: string, path: string) => {
      if (specificationId === null) return;
      if (inlineDraft !== null && inlineDraft.draftId !== draftId) {
        discardIfEmpty(inlineDraft.draftId, selectedDraftId === inlineDraft.draftId);
      }
      setOpenCard(null);
      setOpenDraftCard({ specificationId, draftId, path });
    },
    [specificationId, inlineDraft, selectedDraftId, discardIfEmpty],
  );
  const { add: addDraft } = drafts;
  const beginInlineDraft = useCallback(
    (draft: Draft, anchor: DiscussionAnchor | null, path: string) => {
      addDraft(draft, anchor ?? undefined);
      openInlineDraft(draft.id, path);
    },
    [addDraft, openInlineDraft],
  );

  const newDiscussion = useCallback(() => {
    if (specificationId === null) return;
    setCreationFailure(null);
    void startNewDiscussion(specificationOwner(specificationId)).then((composer) => {
      if (composer.kind === "ready") {
        addDraft(composer.draft);
        selectDraft(composer.draft.id);
        showViewOf(specificationId, "discussions");
      } else {
        setCreationFailure(composer.failure);
      }
    });
  }, [specificationId, addDraft, selectDraft, showViewOf]);

  const { posted } = drafts;
  const { reload: reloadAnchors } = anchors;
  const adoptPosted = useCallback(
    (draftId: string, receipt: SubmitReceipt) => {
      posted(draftId, receipt.conversation_id);
      reloadAnchors();
      if (shownKey === null) return;
      if (selectedDraftId === draftId) {
        setSelection({ owner: shownKey, kind: "conversation", id: receipt.conversation_id });
      }
      if (specificationId === null) return;
      if (inlineDraft?.draftId === draftId) {
        // The card follows the discussion the composer became.
        setOpenDraftCard(null);
        setOpenCard({ specificationId, conversationId: receipt.conversation_id, path: inlineDraft.path });
      }
    },
    [posted, reloadAnchors, shownKey, specificationId, selectedDraftId, inlineDraft],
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

  // The new passage is chosen in the reader, so reattaching shows Document.
  const beginReattach = useCallback(
    (request: ReattachRequest) => {
      setReattach(request);
      showViewOf(request.specificationId, "document");
    },
    [showViewOf],
  );
  const cancelReattach = useCallback(() => {
    setReattach(null);
  }, []);
  const dismissCreationFailure = useCallback(() => {
    setCreationFailure(null);
  }, []);
  const showInDocument = useCallback(
    (conversationId: string) => {
      const anchor: DiscussionAnchor | undefined = anchors.anchors.get(conversationId);
      const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
      if (specificationId === null || attachment?.kind !== "attached") return;
      showViewOf(specificationId, "document");
      openDocument?.(specificationId, attachment.path);
      openInline(conversationId, attachment.path);
      setReveal({ conversationId, path: attachment.path, serial: ++revealSerial.current });
    },
    [anchors.anchors, specificationId, openDocument, openInline, showViewOf],
  );
  const selectAtPassage = useCallback(
    (id: string) => {
      if (specificationId === null || shownKey === null) return;
      if (selectedDraftId !== null) discardIfEmpty(selectedDraftId, inlineDraft?.draftId === selectedDraftId);
      setSelection({ owner: shownKey, kind: "conversation", id });
      showInDocument(id);
    },
    [specificationId, shownKey, selectedDraftId, inlineDraft, discardIfEmpty, showInDocument],
  );
  const draftAnchors = drafts.anchors;
  const showDraftInDocument = useCallback(
    (draftId: string) => {
      const anchor: DiscussionAnchor | undefined = draftAnchors.get(draftId);
      const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
      if (specificationId === null || attachment?.kind !== "attached") return;
      showViewOf(specificationId, "document");
      openDocument?.(specificationId, attachment.path);
      openInlineDraft(draftId, attachment.path);
      setReveal({ conversationId: draftId, path: attachment.path, serial: ++revealSerial.current });
    },
    [draftAnchors, specificationId, openDocument, openInlineDraft, showViewOf],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((existing) => (existing?.serial === serial ? null : existing));
  }, []);

  const value = useMemo<DiscussionsState>(
    () => ({
      owner,
      specificationId,
      view,
      showView,
      showViewOf,
      toggleView,
      showResolved,
      setShowResolved,
      selectedId,
      select,
      selectAtPassage,
      canComment: mayComment,
      canDelete: mayDelete,
      selectedDraftId,
      selectDraft,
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
      inline,
      openInline,
      closeInline,
      inlineDraft,
      openInlineDraft,
      beginInlineDraft,
      closeInlineDraft,
      inlineCardWidth,
      setInlineCardWidth,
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
      view,
      showView,
      showViewOf,
      toggleView,
      showResolved,
      selectedId,
      select,
      selectAtPassage,
      mayComment,
      mayDelete,
      selectedDraftId,
      selectDraft,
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
      inline,
      openInline,
      closeInline,
      inlineDraft,
      openInlineDraft,
      beginInlineDraft,
      closeInlineDraft,
      inlineCardWidth,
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
