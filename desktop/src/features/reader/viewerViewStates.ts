/**
 * The view states extension viewers save, kept in memory for this app session only (never saved to
 * disk), keyed by extension, specification and document path. Only the most recently saved
 * {@link maxViewStates} documents are kept; saving one more drops the oldest.
 */

/** How many documents keep a view state. */
export const maxViewStates = 100;

// A Map iterates in insertion order, so re-inserting on every save keeps the oldest save first.
const states = new Map<string, unknown>();

function key(pluginId: string, specificationId: string, path: string): string {
  return JSON.stringify([pluginId, specificationId, path]);
}

/** The view state saved for the document, or `null` when none is kept. */
export function savedViewState(pluginId: string, specificationId: string, path: string): unknown {
  const k = key(pluginId, specificationId, path);
  return states.has(k) ? states.get(k) : null;
}

/** Keeps `state` as the document's view state, replacing what was saved before. */
export function saveViewState(pluginId: string, specificationId: string, path: string, state: unknown): void {
  const k = key(pluginId, specificationId, path);
  states.delete(k);
  states.set(k, state);
  if (states.size > maxViewStates) {
    const oldest = states.keys().next();
    if (oldest.done !== true) states.delete(oldest.value);
  }
}
