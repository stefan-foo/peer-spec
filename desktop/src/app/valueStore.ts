import { useSyncExternalStore } from "react";

/**
 * One observable value (SPEC-015 DD-04): its owner replaces it and components read it with
 * {@link useStoreValue} selectors, so a change re-renders only the components whose selected value
 * changed. Setting the same value (`Object.is`) notifies nobody. Never mutate a held value.
 */
export class ValueStore<T> {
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
export function useStoreValue<T, S>(store: ValueStore<T>, select: (value: T) => S): S {
  return useSyncExternalStore(store.subscribe, () => select(store.get()));
}
