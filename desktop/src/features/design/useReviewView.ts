import { useCallback, useEffect, useRef, useState } from "react";

import type { DesignView, ReplacedView } from "../../generated/bindings";
import { endDesignView, registerDesignView } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** One side of a rendered review: the design as the proposal found it, or as it leaves it. */
export type ReviewSide = "before" | "after";

/** Ends a view of this window; see `useDesignView` for why a failure leaves nothing to act on. */
function releaseView(viewId: string): void {
  endDesignView(viewId).catch(() => undefined);
}

/**
 * The view of one side of a proposal's design (SPEC-024 REQ-186.3, design §4): registers a
 * `ProposalBefore` or `ProposalAfter` view for this window while mounted and ends it on unmount.
 * The core serves the proposal's recorded bytes for the files it contains and the live files for
 * the rest. `frameLoaded` is the frame's `load` handler: a second `load` means the frame navigated
 * away, which registers the view again with the navigation listed as blocked.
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
  const [view, setView] = useState<DesignView | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const current = useRef<DesignView | null>(null);
  const loads = useRef(0);

  const register = useCallback(
    (replaces: ReplacedView | null, isCurrent: () => boolean) => {
      registerDesignView({
        specification_id: specificationId,
        relative_path: path,
        source:
          side === "before"
            ? { ProposalBefore: { proposal_id: proposalId } }
            : { ProposalAfter: { proposal_id: proposalId, variant: null } },
        replaces,
      }).then(
        (registered) => {
          if (!isCurrent()) {
            releaseView(registered.view_id);
            return;
          }
          current.current = registered;
          loads.current = 0;
          setFailure(null);
          setView(registered);
        },
        (error: unknown) => {
          if (isCurrent()) setFailure(describeFailure(error));
        },
      );
    },
    [specificationId, path, proposalId, side],
  );

  useEffect(() => {
    let active = true;
    register(null, () => active);
    return () => {
      active = false;
      const last = current.current;
      current.current = null;
      if (last !== null) releaseView(last.view_id);
    };
  }, [register]);

  const frameLoaded = useCallback(() => {
    loads.current += 1;
    const shown = current.current;
    if (shown !== null && loads.current > 1) {
      register({ view_id: shown.view_id, navigation_blocked: true }, () => current.current === shown);
    }
  }, [register]);

  return { view, failure, frameLoaded };
}
