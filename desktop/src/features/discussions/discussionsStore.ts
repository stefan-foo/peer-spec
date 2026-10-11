import { useSyncExternalStore } from "react";

/**
 * One piece of the discussions state (SPEC-015 DD-04): a value the Discussions provider owns and
 * components read with {@link useStoreValue} selectors, so a change re-renders only the components
 * whose selected value changed. Setting the same value (`Object.is`) notifies nobody.
 */
export class DiscussionsStore<T> {
  private value: T;
  private readonly listeners = new Set<() => void>();

  constructor(initial: T) {
    this.value = initial;
  }

  readonly get = (): T => this.value;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  set(next: T): void {
    if (Object.is(next, this.value)) return;
    this.value = next;
    for (const listener of [...this.listeners]) listener();
  }

  update(change: (current: T) => T): void {
    this.set(change(this.value));
  }
}

/**
 * Reads `select(value)` of `store` and renders again only when it changes. `select` must return a
 * primitive or a reference the store's value holds, never a new object per call.
 */
export function useStoreValue<T, S>(store: DiscussionsStore<T>, select: (value: T) => S): S {
  return useSyncExternalStore(store.subscribe, () => select(store.get()));
}
