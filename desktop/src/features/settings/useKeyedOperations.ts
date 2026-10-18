import { useCallback, useEffect, useRef, useState } from "react";

import { cancelOperation, newOperationId } from "../../ipc/projects";

/** What {@link useKeyedOperations} offers a page that runs one cancellable operation per key. */
export interface KeyedOperations<K, A> {
  /** The keys whose operation is running, with the `action` each was started for. */
  running: ReadonlyMap<K, A>;
  /**
   * Runs `call` as the operation of `key` under a fresh operation id and returns its result once
   * `key` is no longer running; `undefined` (nothing started) while `key` already runs.
   */
  start: <T>(key: K, action: A, call: (operationId: string) => Promise<T>) => Promise<T> | undefined;
  /** Cancels the running operation of `key`; the operation then settles as cancelled. */
  cancel: (key: K) => Promise<unknown>;
}

/**
 * One cancellable core operation per key (a provider): the operation ids, the map of running keys
 * and the cancellation of every operation still running when the page goes, so no provider child
 * outlives it. How an operation's result reads is the caller's.
 */
export function useKeyedOperations<K, A>(): KeyedOperations<K, A> {
  const [running, setRunning] = useState<ReadonlyMap<K, A>>(new Map());
  const ids = useRef(new Map<K, string>());

  useEffect(() => {
    const held = ids.current;
    return () => {
      for (const id of held.values()) void cancelOperation(id).catch(() => undefined);
    };
  }, []);

  const start = useCallback(
    <T>(key: K, action: A, call: (operationId: string) => Promise<T>): Promise<T> | undefined => {
      if (ids.current.has(key)) return undefined;
      const operationId = newOperationId();
      ids.current.set(key, operationId);
      setRunning((held) => new Map(held).set(key, action));
      return call(operationId).finally(() => {
        ids.current.delete(key);
        setRunning((held) => {
          const next = new Map(held);
          next.delete(key);
          return next;
        });
      });
    },
    [],
  );

  const cancel = useCallback((key: K): Promise<unknown> => {
    const operationId = ids.current.get(key);
    return operationId === undefined ? Promise.resolve() : cancelOperation(operationId);
  }, []);

  return { running, start, cancel };
}
