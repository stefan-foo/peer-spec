import { useSyncExternalStore } from "react";

/**
 * One clock for every relative time in the window (discussion lists, transcript days, the
 * notification inbox): a single timer, started by the first subscriber and stopped with the last,
 * fires at each minute boundary, so local midnight is one of its ticks. Views read the minute and
 * never run timers of their own.
 */
const minuteClock = (() => {
  let now = Date.now();
  let timer: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();
  const schedule = () => {
    timer = setTimeout(
      () => {
        now = Date.now();
        for (const listener of [...listeners]) listener();
        schedule();
      },
      60_000 - (Date.now() % 60_000),
    );
  };
  return {
    subscribe: (listener: () => void): (() => void) => {
      listeners.add(listener);
      if (timer === null) {
        now = Date.now();
        schedule();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
      };
    },
    read: (): number => now,
  };
})();

/** The current time, updated once a minute, for relative times. */
export function useMinuteClock(): Date {
  const now = useSyncExternalStore(minuteClock.subscribe, minuteClock.read);
  return new Date(now);
}
