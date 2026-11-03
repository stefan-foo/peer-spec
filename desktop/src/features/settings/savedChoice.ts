import { useCallback, useEffect, useRef, useState } from "react";

import { describeFailure } from "../../ipc/host";

/** How long "Saved" stays beside a row after its value was written. */
export const savedStatusMilliseconds = 2000;

/** What a choice row shows at its right edge. */
export type RowStatus =
  | { kind: "idle" }
  // The write is in flight; the row is disabled until it ends.
  | { kind: "writing" }
  | { kind: "saved" }
  // The write failed; the control shows the stored value again.
  | { kind: "failed"; message: string };

/** The state of one choice row that saves when it changes, and what drives it. */
export interface SavedChoice<T> {
  /** What the control shows: the choice being written, else the stored value (`null` until loaded). */
  value: T | null;
  status: RowStatus;
  /** Whether the row is disabled: nothing is loaded yet, or its own write is in flight. */
  busy: boolean;
  /** Sets the stored value after it was read; a read is not a change and shows no status. */
  load: (stored: T) => void;
  /** Writes `next`; ignored while a write is in flight (the row is disabled then). */
  choose: (next: T) => void;
  /** Writes the choice that failed again. */
  retry: () => void;
}

/**
 * The save rule for choice controls (switch, pop-up, segmented): a change is written at once, the
 * row shows "Saving…" while it is written and "Saved" for {@link savedStatusMilliseconds}, and a
 * failed write puts the stored value back and keeps the failure and a Retry for the row. The row is
 * disabled only while its own write is in flight, so writes to one value are serialized.
 *
 * `write` persists one value and rejects when it was not saved.
 */
export function useSavedChoice<T>(write: (value: T) => Promise<void>): SavedChoice<T> {
  const [stored, setStored] = useState<T | null>(null);
  const [pending, setPending] = useState<{ value: T } | null>(null);
  const [status, setStatus] = useState<RowStatus>({ kind: "idle" });
  const [failed, setFailed] = useState<{ value: T } | null>(null);
  const writeRef = useRef(write);
  const mounted = useRef(false);
  const savedTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    writeRef.current = write;
  }, [write]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      window.clearTimeout(savedTimer.current);
    };
  }, []);

  const run = useCallback(async (next: T): Promise<void> => {
    window.clearTimeout(savedTimer.current);
    setPending({ value: next });
    setFailed(null);
    setStatus({ kind: "writing" });
    try {
      await writeRef.current(next);
    } catch (error: unknown) {
      if (!mounted.current) return;
      setPending(null);
      setFailed({ value: next });
      setStatus({ kind: "failed", message: describeFailure(error) });
      return;
    }
    if (!mounted.current) return;
    setStored(next);
    setPending(null);
    setStatus({ kind: "saved" });
    savedTimer.current = window.setTimeout(() => {
      setStatus((current) => (current.kind === "saved" ? { kind: "idle" } : current));
    }, savedStatusMilliseconds);
  }, []);

  const choose = useCallback(
    (next: T): void => {
      if (pending !== null || stored === null) return;
      void run(next);
    },
    [pending, stored, run],
  );

  const retry = useCallback((): void => {
    if (pending === null && failed !== null) {
      void run(failed.value);
    }
  }, [pending, failed, run]);

  return {
    value: pending === null ? stored : pending.value,
    status,
    busy: stored === null || pending !== null,
    load: setStored,
    choose,
    retry,
  };
}
