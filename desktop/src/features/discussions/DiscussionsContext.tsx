import { type ReactNode, createContext, useCallback, useContext, useMemo, useRef, useState } from "react";

import type { DiscussionAnchor, DiscussionFilter, DiscussionScope } from "../../generated/bindings";
import { attachmentOf, defaultStatusFilter } from "./discussionModel";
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

/** What the discussions panel, the reader's markers and the toolbar share. */
export interface DiscussionsState {
  /** The specification whose discussions are shown, or `null` when none is selected. */
  specificationId: string | null;
  panelOpen: boolean;
  setPanelOpen: (open: boolean) => void;
  scope: DiscussionScope;
  setScope: (scope: DiscussionScope) => void;
  filter: DiscussionFilter;
  setFilter: (filter: DiscussionFilter) => void;
  /** The open discussion of this specification; kept while the panel is closed. */
  selectedId: string | null;
  select: (id: string | null) => void;
  /** Opens the panel on a discussion, in its own scope. */
  openDiscussion: (id: string, scope: DiscussionScope) => void;
  /** The inline discussions of the specification with their current attachment. */
  anchors: SpecificationAnchors;
  reattach: ReattachRequest | null;
  beginReattach: (request: ReattachRequest) => void;
  cancelReattach: () => void;
  /** Opens the document an attached inline discussion is on and focuses its marker there. */
  showInDocument: (conversationId: string) => void;
  reveal: RevealRequest | null;
  /** The reader focused the requested marker. */
  revealed: (serial: number) => void;
}

const DiscussionsContext = createContext<DiscussionsState | null>(null);

/**
 * Presentation state of the discussions of the shown specification: whether the panel is open, the
 * list's scope and status filter, the open discussion, a pending reattachment and a request to
 * reveal a passage. It stays in memory for the window's lifetime, so navigation keeps what was
 * chosen. It reads the specification's inline anchors once for the list and the reader's markers.
 * `openDocument` selects a document in the app, for Show in document.
 */
export function DiscussionsProvider({
  specificationId,
  openDocument,
  children,
}: {
  specificationId: string | null;
  openDocument: (specificationId: string, path: string) => void;
  children: ReactNode;
}) {
  const [panelOpen, setPanelOpen] = useState(false);
  const [scope, setScope] = useState<DiscussionScope>("Global");
  const [filter, setFilter] = useState<DiscussionFilter>(defaultStatusFilter);
  const [selection, setSelection] = useState<{ specificationId: string; id: string } | null>(null);
  const [reattach, setReattach] = useState<ReattachRequest | null>(null);
  const [reveal, setReveal] = useState<RevealRequest | null>(null);
  const revealSerial = useRef(0);
  const anchors = useSpecificationAnchors(specificationId);

  const selectedId =
    selection !== null && selection.specificationId === specificationId ? selection.id : null;
  const select = useCallback(
    (id: string | null) => {
      setSelection(id === null || specificationId === null ? null : { specificationId, id });
    },
    [specificationId],
  );
  const openDiscussion = useCallback(
    (id: string, discussionScope: DiscussionScope) => {
      if (specificationId === null) return;
      setScope(discussionScope);
      setSelection({ specificationId, id });
      setPanelOpen(true);
    },
    [specificationId],
  );
  const beginReattach = useCallback((request: ReattachRequest) => {
    setReattach(request);
  }, []);
  const cancelReattach = useCallback(() => {
    setReattach(null);
  }, []);
  const showInDocument = useCallback(
    (conversationId: string) => {
      const anchor: DiscussionAnchor | undefined = anchors.anchors.get(conversationId);
      const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
      if (specificationId === null || attachment?.kind !== "attached") return;
      openDocument(specificationId, attachment.path);
      setReveal({ conversationId, path: attachment.path, serial: ++revealSerial.current });
    },
    [anchors.anchors, specificationId, openDocument],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((current) => (current?.serial === serial ? null : current));
  }, []);

  const value = useMemo<DiscussionsState>(
    () => ({
      specificationId,
      panelOpen,
      setPanelOpen,
      scope,
      setScope,
      filter,
      setFilter,
      selectedId,
      select,
      openDiscussion,
      anchors,
      reattach,
      beginReattach,
      cancelReattach,
      showInDocument,
      reveal,
      revealed,
    }),
    [
      specificationId,
      panelOpen,
      scope,
      filter,
      selectedId,
      select,
      openDiscussion,
      anchors,
      reattach,
      beginReattach,
      cancelReattach,
      showInDocument,
      reveal,
      revealed,
    ],
  );
  return <DiscussionsContext.Provider value={value}>{children}</DiscussionsContext.Provider>;
}

/** The shared discussions state; use inside a {@link DiscussionsProvider}. */
export function useDiscussions(): DiscussionsState {
  const state = useContext(DiscussionsContext);
  if (state === null) {
    throw new Error("useDiscussions needs a DiscussionsProvider");
  }
  return state;
}
