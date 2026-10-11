import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { useWorkbenchData } from "../../app/workbenchData";
import { specificationMarks } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { type MarksBySpecification, marksById } from "./specificationMarks";

/** The navigator's specification state marks and why the last read of them failed. */
export interface SpecificationMarksState {
  marks: MarksBySpecification;
  failure: string | null;
}

const followedKey = (): string => entityKeys.conversations;

/**
 * The state marks of every specification (`specification_marks`), read when the window is ready
 * and again whenever the change feed reports a discussion change (`DiscussionGroupChanged`) or a
 * catalog change. The core decides what needs the person, what awaits review and what is working;
 * a failed read keeps the last marks with its failure.
 */
export function useSpecificationMarks(): SpecificationMarksState {
  const { cache, ready } = useWorkbenchData();
  const [state, setState] = useState<SpecificationMarksState>({ marks: new Map(), failure: null });
  const request = useCoalescedRead("specification-marks", followedKey, async (_id, isCurrent) => {
    try {
      const marks = marksById(await specificationMarks(null));
      if (isCurrent()) setState({ marks, failure: null });
    } catch (error: unknown) {
      if (isCurrent()) setState((held) => ({ ...held, failure: describeFailure(error) }));
    }
  });
  useEffect(
    () => (ready ? cache.subscribe(entityKeys.catalog, request) : undefined),
    [cache, ready, request],
  );
  return state;
}
