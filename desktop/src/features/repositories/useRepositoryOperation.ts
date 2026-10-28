import { useCallback, useEffect, useRef, useState } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import type { OperationProgress } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { progressForOperation } from "./repositoryModel";

/** How a Git command ended. A stopped command is a failure, not `cancelled`: it reports leftover locks. */
export type OperationResult<T> =
  | { kind: "done"; value: T }
  // The core stopped before it changed anything (code `cancelled`); not shown as a failure.
  | { kind: "cancelled" }
  // The core's message as it is, including Git's own text and any lock-file guidance.
  | { kind: "failed"; message: string };

/** The command a dialog is waiting for. */
export interface RunningOperation {
  label: string;
  /** The newest Git progress sample for it, `null` until Git reports one. */
  progress: OperationProgress | null;
  /** Cancel was requested; the command settles when the core has stopped Git. */
  cancelling: boolean;
}

/** One cancellable Git command at a time, with its progress. */
export interface RepositoryOperation {
  running: RunningOperation | null;
  /**
   * Why the latest cancel request did not reach the core. Shown while that command runs; a new
   * request or the command's settlement clears it.
   */
  cancelFailure: string | null;
  /**
   * Runs `command` under a fresh operation identifier and follows its `OperationProgressed`
   * notices from this window's change feed, which carry progress for exactly that identifier.
   */
  run: <T>(label: string, command: (operationId: string) => Promise<T>) => Promise<OperationResult<T>>;
  /** Asks the core to stop the running command; its own call then settles. */
  cancel: () => void;
}

/**
 * Runs the dialogs' Git commands (fetch, switch, worktree create, open and delete) as cancellable
 * operations. Progress comes from the change feed through the window's cache, and nothing polls.
 * The observer is registered before the command starts, so no sample is missed.
 */
export function useRepositoryOperation(): RepositoryOperation {
  const { cache } = useWorkbenchData();
  const [running, setRunning] = useState<RunningOperation | null>(null);
  const [cancelFailure, setCancelFailure] = useState<string | null>(null);
  const operationId = useRef<string | null>(null);

  const run = useCallback(
    async <T>(label: string, command: (operationId: string) => Promise<T>): Promise<OperationResult<T>> => {
      if (operationId.current !== null) {
        return { kind: "failed", message: "Another Git command is still running." };
      }
      const id = newOperationId();
      operationId.current = id;
      setCancelFailure(null);
      setRunning({ label, progress: null, cancelling: false });
      const stopFollowing = cache.observeNotices((notices) => {
        const progress = progressForOperation(notices, id);
        if (progress !== null) {
          setRunning((current) => (current === null ? current : { ...current, progress }));
        }
      });
      try {
        return { kind: "done", value: await command(id) };
      } catch (error: unknown) {
        return failureCode(error) === "cancelled"
          ? { kind: "cancelled" }
          : { kind: "failed", message: describeFailure(error) };
      } finally {
        stopFollowing();
        operationId.current = null;
        setRunning(null);
        setCancelFailure(null);
      }
    },
    [cache],
  );

  const cancel = useCallback(() => {
    const id = operationId.current;
    if (id === null) {
      return;
    }
    setCancelFailure(null);
    setRunning((current) => (current === null ? current : { ...current, cancelling: true }));
    cancelOperation(id).catch((error: unknown) => {
      // The command may have settled while the request was in flight; its failure is then stale.
      if (operationId.current !== id) {
        return;
      }
      setRunning((current) => (current === null ? current : { ...current, cancelling: false }));
      setCancelFailure(`Git could not be stopped: ${describeFailure(error)}`);
    });
  }, []);

  // Unexpected navigation still requests cancellation. Normal dismissal keeps the surface mounted
  // until its command settles, so progress, cancellation failures and leftover locks stay visible.
  useEffect(
    () => () => {
      cancel();
    },
    [cancel],
  );

  return { running, cancelFailure, run, cancel };
}
