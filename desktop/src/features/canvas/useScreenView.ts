import { useCallback, useEffect, useRef, useState } from "react";

import type { DesignView, ReplacedView } from "../../generated/bindings";
import { endDesignView, registerDesignView } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** Ends a view of this window; see `useDesignView` for why a failure leaves nothing to act on. */
function releaseView(viewId: string): void {
  endDesignView(viewId).catch(() => undefined);
}

/**
 * The live view of one canvas screen (SPEC-024 REQ-232.3, REQ-189.4): registers a `Live` view of
 * the screen's design at `revision` while the screen runs live, registers a new one when the
 * revision or the project's trust changes, and ends it when the screen stops running live or the
 * canvas closes. `frameLoaded` is the frame's `load` handler: a second `load` means the frame
 * navigated away, which registers the view again with the navigation listed as blocked. With
 * `proposal` the view shows that proposal's after side of the design instead (a canvas result,
 * REQ-238.2).
 */
export function useScreenView({
  specificationId,
  path,
  revision,
  proposal = null,
  trust,
}: {
  specificationId: string;
  path: string;
  revision: string;
  proposal?: string | null;
  /** The trust the core decides scripts from; a change registers a new view. */
  trust: string | null;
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
          proposal === null
            ? { Live: { expected_revision: revision } }
            : { ProposalAfter: { proposal_id: proposal, variant: null } },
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
    [specificationId, path, revision, proposal],
  );

  useEffect(() => {
    let active = true;
    register(null, () => active);
    return () => {
      active = false;
      const last = current.current;
      current.current = null;
      if (last !== null) releaseView(last.view_id);
      setView(null);
    };
    // `trust` is a dependency on purpose: the core decides scripts from it.
  }, [register, trust]);

  const frameLoaded = useCallback(() => {
    loads.current += 1;
    const shown = current.current;
    if (shown !== null && loads.current > 1) {
      register({ view_id: shown.view_id, navigation_blocked: true }, () => current.current === shown);
    }
  }, [register]);

  return { view, failure, frameLoaded };
}
