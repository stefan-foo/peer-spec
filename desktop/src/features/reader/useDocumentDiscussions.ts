import type { DiscussionAnchor, Draft } from "../../generated/bindings";
import {
  type DiscussionActions,
  type ReattachRequest,
  type RevealRequest,
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useDraftAnchors,
  useOpenDiscussionId,
  useReattachRequest,
  useRevealRequest,
  useUnpostedDrafts,
} from "../discussions/DiscussionsContext";
import type { SpecificationAnchors } from "../discussions/useSpecificationAnchors";

/** The part of the discussions state a document's reader shows and acts on. */
export interface DocumentDiscussions {
  anchors: SpecificationAnchors;
  /** The unposted inline composers' anchors, by draft id. */
  draftAnchors: ReadonlyMap<string, DiscussionAnchor>;
  /** The unposted discussions, one of which may be the composer open at a target in the text. */
  unposted: ReadonlyArray<Draft>;
  reattach: ReattachRequest | null;
  reveal: RevealRequest | null;
  /** The discussion whose thread the panel shows, whose marker is the focused one. */
  openId: string | null;
  canComment: boolean;
  actions: DiscussionActions;
}

/**
 * The discussions state the reader reads (SPEC-015 REQ-098.1): only what its markers, pins and
 * pointer mode show, so selecting a row in the list or a reply composer joining the drafts does not
 * render the document again.
 */
export function useDocumentDiscussions(): DocumentDiscussions {
  return {
    anchors: useDiscussionAnchors(),
    draftAnchors: useDraftAnchors(),
    unposted: useUnpostedDrafts(),
    reattach: useReattachRequest(),
    reveal: useRevealRequest(),
    openId: useOpenDiscussionId(),
    canComment: useDiscussionScope().canComment,
    actions: useDiscussionActions(),
  };
}
