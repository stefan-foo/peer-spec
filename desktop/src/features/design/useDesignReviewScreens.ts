import { useEffect, useState } from "react";

import type { DesignReviewViews } from "../../generated/bindings";
import { designReviewViews } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/**
 * Whether `path` may be a design, so a change card asks the core which of its files are screens.
 * Only a filter that saves a call for changes of text documents: the core's answer decides.
 */
export function mayBeDesign(path: string): boolean {
  return /\.html?$/i.test(path);
}

/**
 * The designs proposal `proposalId` contains, with the elements to outline on each side
 * (`design_review_views`, SPEC-024 REQ-186), read once while `wanted`. A proposal's recorded sides
 * never change, so nothing reads them again.
 */
export function useDesignReviewScreens(
  proposalId: string,
  wanted: boolean,
): { views: DesignReviewViews | null; failure: string | null } {
  const [state, setState] = useState<{ proposalId: string; views: DesignReviewViews | null; failure: string | null } | null>(
    null,
  );
  const known = state?.proposalId === proposalId;
  useEffect(() => {
    if (!wanted || known) return;
    let active = true;
    designReviewViews(proposalId).then(
      (views) => {
        if (active) setState({ proposalId, views, failure: null });
      },
      (error: unknown) => {
        if (active) setState({ proposalId, views: null, failure: describeFailure(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [proposalId, wanted, known]);
  return known ? { views: state.views, failure: state.failure } : { views: null, failure: null };
}
