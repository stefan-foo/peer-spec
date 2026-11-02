import { useCallback, useState } from "react";

import { describeFailure } from "../../ipc/host";

/** One update command a view runs: whether it is running and why it was rejected. */
export interface UpdateAction {
  busy: boolean;
  /** Why the last run was rejected; cleared when the next one starts. */
  failure: string | null;
  run: (action: () => Promise<void>) => void;
}

/**
 * Runs the update commands of one view. The updater's own failures arrive in its status; a
 * rejection here means the command itself did not run (the host refused or is unreachable).
 */
export function useUpdateAction(): UpdateAction {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const run = useCallback((action: () => Promise<void>): void => {
    setBusy(true);
    setFailure(null);
    action().then(
      () => {
        setBusy(false);
      },
      (error: unknown) => {
        setBusy(false);
        setFailure(describeFailure(error));
      },
    );
  }, []);
  return { busy, failure, run };
}
