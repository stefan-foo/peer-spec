import { useCallback, useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import type { DesignResults } from "../../generated/bindings";
import { designResults } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

const none: DesignResults = { results: [], applied: null, cooking: [] };

/**
 * The agent results of one design (`design_results`, SPEC-024 design §18), read again whenever a
 * discussion, a decision or the saved file changes: a new or revised proposal, a decision made here
 * or elsewhere, a turn that starts or ends and a look-again check that is answered all come as
 * discussion or editing notices, so a decided result leaves the screen on the next notice. A failed
 * read keeps the last results and says why.
 */
export function useDesignResults(specificationId: string, path: string, revision: string) {
  const [state, setState] = useState<{ key: string; results: DesignResults } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const changes = useEntityRevision(
    entityKeys.conversations,
    entityKeys.editing(specificationId),
    entityKeys.document(specificationId, path),
  );
  const key = `${specificationId}\u0000${path}`;
  const [reads, setReads] = useState(0);
  useEffect(() => {
    let active = true;
    designResults(specificationId, path).then(
      (results) => {
        if (!active) return;
        setState({ key, results });
        setFailure(null);
      },
      (error: unknown) => {
        if (active) setFailure(describeFailure(error));
      },
    );
    return () => {
      active = false;
    };
  }, [specificationId, path, key, revision, changes, reads]);
  /** Reads the results again at once, after a decision this window made. */
  const refresh = useCallback(() => {
    setReads((count) => count + 1);
  }, []);
  const loaded = state?.key === key;
  // The view waits for the first read, so a design with a result does not load its saved file first.
  return { results: loaded ? state.results : none, loaded: loaded || failure !== null, failure, refresh };
}
