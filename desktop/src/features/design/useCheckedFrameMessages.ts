import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { DesignMessage } from "../../generated/bindings";
import { checkDesignMessage } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** The most JSON characters a frame's message may take before it is checked; the probe's largest (a pick) is far smaller. */
const maximumMessageCharacters = 64 * 1024;
/** The most messages of one frame waiting for the core's check; a frame posting faster loses the rest. */
const maximumPendingPerFrame = 32;

/**
 * A message from one of the frames, as it was when it arrived: `key` names the frame (pending
 * checks are counted per frame), `viewId` the view it is checked for, `toolActive` whether that
 * frame held a tool. Callers add what else they need to know at arrival.
 */
export interface FrameArrival {
  key: string;
  viewId: string;
  toolActive: boolean;
}

/** What the listener asks of its user, read as it is at the time of each message. */
export interface CheckedFrameMessageHandlers<A extends FrameArrival> {
  /** The frame `source` belongs to, or `null` for a window that is not one of them. */
  arrive: (source: MessageEventSource) => A | null;
  /** Whether the frame still shows the view the message was checked for. */
  isCurrent: (arrival: A) => boolean;
  /** Acts on a checked message of a current frame. */
  apply: (arrival: A, message: DesignMessage) => void;
  /** What the failure says before the reason, e.g. "A message from the design could not be checked". */
  failureText: string;
}

/**
 * Whether `data` could be a design message: a plain object whose JSON stays within
 * {@link maximumMessageCharacters}. Anything else (a string, an array, a huge or cyclic object)
 * is dropped here, before it costs a call to the core; the core still checks what passes.
 */
function plausibleMessage(data: unknown): boolean {
  if (data === null || typeof data !== "object" || Object.getPrototypeOf(data) !== Object.prototype) return false;
  try {
    return JSON.stringify(data).length <= maximumMessageCharacters;
  } catch {
    // Cyclic or not serializable: no design message is.
    return false;
  }
}

/**
 * The application's side of a set of design frames (SPEC-024 design §6): one `message` listener
 * that takes messages from the frames `arrive` recognizes only, drops implausible ones and those
 * beyond {@link maximumPendingPerFrame} waiting for one frame, has the core check the rest
 * (`check_design_message`) and applies the verdicts in the order the messages arrived, not the
 * order they resolve. A verdict for a frame that no longer shows the view is dropped. Returns why
 * a message could not be checked.
 */
export function useCheckedFrameMessages<A extends FrameArrival>(handlers: CheckedFrameMessageHandlers<A>) {
  const [failure, setFailure] = useState<string | null>(null);
  const latest = useRef(handlers);
  useLayoutEffect(() => {
    latest.current = handlers;
  });
  const queue = useRef<Promise<void>>(Promise.resolve());
  const pending = useRef(new Map<string, number>());

  useEffect(() => {
    const counts = pending.current;
    const onMessage = (event: MessageEvent) => {
      if (event.source === null) return;
      const arrival = latest.current.arrive(event.source);
      if (arrival === null || !plausibleMessage(event.data)) return;
      const waiting = counts.get(arrival.key) ?? 0;
      if (waiting >= maximumPendingPerFrame) return;
      counts.set(arrival.key, waiting + 1);
      const data: unknown = event.data;
      queue.current = queue.current.then(async () => {
        try {
          const message = await checkDesignMessage(arrival.viewId, data, arrival.toolActive);
          if (latest.current.isCurrent(arrival)) latest.current.apply(arrival, message);
        } catch (error: unknown) {
          // A message the core could not check is not acted on.
          if (latest.current.isCurrent(arrival)) {
            setFailure(`${latest.current.failureText}: ${describeFailure(error)}`);
          }
        } finally {
          const left = (counts.get(arrival.key) ?? 1) - 1;
          if (left > 0) counts.set(arrival.key, left);
          else counts.delete(arrival.key);
        }
      });
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, []);

  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);

  return { failure, dismissFailure };
}
