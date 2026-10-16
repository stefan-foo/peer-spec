import { type ReactNode, createContext, useCallback, useContext, useMemo, useRef, useState } from "react";

/** Explicit document reveal, retained until the renderer acknowledges its serial. */
export interface SuggestionReveal {
  specificationId: string;
  path: string;
  passageId: string;
  serial: number;
}

/** Window-owned review requests shared between the reader and every discussion presentation. */
interface ReviewNavigation {
  canOpenDocument: boolean;
  reveal: SuggestionReveal | null;
  /**
   * The specification whose pending changes the reader marks, `null` outside a review. A pending
   * change is shown in the document only while it is being reviewed (SPEC-020 D8): showing a
   * passage starts the review, `endReview` ends it.
   */
  reviewing: string | null;
  show: (specificationId: string, path: string, passageId: string) => void;
  revealed: (serial: number) => void;
  endReview: () => void;
  discussion: { conversationId: string; proposalId: string; serial: number } | null;
  inDiscussion: (specificationId: string, conversationId: string, proposalId: string) => void;
}

const Context = createContext<ReviewNavigation | null>(null);

/** Explicit review navigation only: proposal arrivals never open a file, discussion or slot. */
export function ReviewNavigationProvider({
  openDocument,
  openDiscussion,
  children,
}: {
  openDocument?: ((specificationId: string, path: string) => void) | undefined;
  openDiscussion: (specificationId: string, conversationId: string) => void;
  children: ReactNode;
}) {
  const [reveal, setReveal] = useState<SuggestionReveal | null>(null);
  const [reviewing, setReviewing] = useState<string | null>(null);
  const [discussion, setDiscussion] = useState<ReviewNavigation["discussion"]>(null);
  const serial = useRef(0);
  const show = useCallback(
    (specificationId: string, path: string, passageId: string) => {
      if (openDocument === undefined) return;
      setReviewing(specificationId);
      setReveal({ specificationId, path, passageId, serial: ++serial.current });
      openDocument(specificationId, path);
    },
    [openDocument],
  );
  const revealed = useCallback((request: number) => {
    setReveal((current) => (current?.serial === request ? null : current));
  }, []);
  const endReview = useCallback(() => {
    setReviewing(null);
    setReveal(null);
  }, []);
  const inDiscussion = useCallback(
    (specificationId: string, conversationId: string, proposalId: string) => {
      setDiscussion({ conversationId, proposalId, serial: ++serial.current });
      openDiscussion(specificationId, conversationId);
    },
    [openDiscussion],
  );
  const value = useMemo(
    () => ({
      canOpenDocument: openDocument !== undefined,
      reveal,
      reviewing,
      show,
      revealed,
      endReview,
      discussion,
      inDiscussion,
    }),
    [openDocument, reveal, reviewing, show, revealed, endReview, discussion, inDiscussion],
  );
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

/** Optional for read-only isolated surfaces; every application discussion supplies this context. */
export function useReviewNavigation(): ReviewNavigation | null {
  return useContext(Context);
}
