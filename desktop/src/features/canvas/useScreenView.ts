import type { DesignView } from "../../generated/bindings";
import { useRegisteredView } from "../design/useRegisteredView";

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
  const { view, failure, frameLoaded } = useRegisteredView({
    specificationId,
    path,
    source:
      proposal === null
        ? { Live: { expected_revision: revision } }
        : { ProposalAfter: { proposal_id: proposal, variant: null } },
    renewal: "release",
    // A shown result is registered again too when the saved file changes.
    renew: JSON.stringify([trust, revision]),
  });
  return { view, failure, frameLoaded };
}
