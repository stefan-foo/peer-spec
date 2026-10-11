import { type ReactElement, type ReactNode, createContext, useContext, useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import { specificationMarks } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { type MarksBySpecification, marksById, sameMarks } from "./specificationMarks";

/** The navigator's specification state marks and why the last read of them failed. */
export interface SpecificationMarksState {
  marks: MarksBySpecification;
  failure: string | null;
}

const followedKey = (): string => entityKeys.conversations;

const SpecificationMarksContext = createContext<SpecificationMarksState | null>(null);

/**
 * Reads the state marks of every specification (`specification_marks`) once for the window, when
 * it is ready and again whenever the change feed reports a discussion change
 * (`DiscussionGroupChanged`) or a catalog change, and shares them with the title bar, Home and the
 * navigator (`useSpecificationMarks`). The core decides what needs the person, what awaits review
 * and what is working; a failed read keeps the last marks with its failure. A read that finds the
 * same marks leaves the shared state as it was, so nothing draws again.
 */
export function SpecificationMarksProvider({ children }: { children: ReactNode }): ReactElement {
  const { cache, ready } = useWorkbenchData();
  const [state, setState] = useState<SpecificationMarksState>({ marks: new Map(), failure: null });
  const request = useCoalescedRead("specification-marks", followedKey, async (_id, isCurrent) => {
    try {
      const marks = marksById(await specificationMarks(null));
      if (isCurrent())
        setState((held) =>
          held.failure === null && sameMarks(held.marks, marks) ? held : { marks, failure: null },
        );
    } catch (error: unknown) {
      if (isCurrent()) setState((held) => ({ ...held, failure: describeFailure(error) }));
    }
  });
  useEffect(
    () => (ready ? cache.subscribe(entityKeys.catalog, request) : undefined),
    [cache, ready, request],
  );
  return <SpecificationMarksContext.Provider value={state}>{children}</SpecificationMarksContext.Provider>;
}

/** The window's specification state marks; needs {@link SpecificationMarksProvider} above. */
export function useSpecificationMarks(): SpecificationMarksState {
  const state = useContext(SpecificationMarksContext);
  if (state === null) throw new Error("useSpecificationMarks needs a SpecificationMarksProvider");
  return state;
}
