import type { DesignView } from "../../generated/bindings";
import { useRegisteredView } from "./useRegisteredView";

/** One side of a rendered review: the design as the proposal found it, or as it leaves it. */
export type ReviewSide = "before" | "after";

/**
 * The view of one side of a proposal's design (SPEC-024 REQ-186.3, design §4): registers a
 * `ProposalBefore` or `ProposalAfter` view for this window while mounted and ends it on unmount or
 * when the proposal, design or side changes (the old view is cleared at once). The core serves the
 * proposal's recorded bytes for the files it contains and the live files for the rest.
 * `frameLoaded` is the frame's `load` handler: a second `load` means the frame navigated away,
 * which registers the view again with the navigation listed as blocked.
 */
export function useReviewView({
  specificationId,
  path,
  proposalId,
  side,
}: {
  specificationId: string;
  path: string;
  proposalId: string;
  side: ReviewSide;
}): { view: DesignView | null; failure: string | null; frameLoaded: () => void } {
  const { view, failure, frameLoaded } = useRegisteredView({
    specificationId,
    path,
    source:
      side === "before"
        ? { ProposalBefore: { proposal_id: proposalId } }
        : { ProposalAfter: { proposal_id: proposalId, variant: null } },
    renewal: "release",
  });
  return { view, failure, frameLoaded };
}
