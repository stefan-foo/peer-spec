import { useState, useSyncExternalStore } from "react";

/**
 * One clock for every relative time in the window (discussion lists, transcript days, the
 * notification inbox): a single timer per period, started by the first subscriber and stopped with
 * the last, fires at each period boundary, so local midnight is one of the minute clock's ticks.
 * Views read a clock and never run timers of their own.
 */
function sharedClock(period: number) {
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
      period - (Date.now() % period),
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
}

const minuteClock = sharedClock(60_000);
const secondClock = sharedClock(1_000);

/** The current time, updated once a minute, for relative times. */
export function useMinuteClock(): Date {
  const now = useSyncExternalStore(minuteClock.subscribe, minuteClock.read);
  return new Date(now);
}

/**
 * The current time, updated every second, for the few short-lived times counted in seconds (another
 * person's agent turn, "cooking… 12 s"); it ticks only while such a view is shown.
 */
export function useSecondClock(): Date {
  const now = useSyncExternalStore(secondClock.subscribe, secondClock.read);
  return new Date(now);
}

const minute = 60_000;

/**
 * The current time for an age counted from `since` (a join request's "40 s ago", then "2 min ago"):
 * from the second clock during the age's first minute, from the minute clock after it. It never
 * reads earlier than the time it changed clocks, as a clock nobody followed holds its last tick.
 */
export function useAgeClock(since: number): Date {
  const [phase, setPhase] = useState(() => {
    const at = Date.now();
    return { seconds: at - since < minute, from: at };
  });
  const clock = phase.seconds ? secondClock : minuteClock;
  const now = Math.max(useSyncExternalStore(clock.subscribe, clock.read), phase.from);
  if (phase.seconds && now - since >= minute) setPhase({ seconds: false, from: now });
  return new Date(now);
}
