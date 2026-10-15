import { useEffect, useSyncExternalStore } from "react";

import { ChangeFollowingStore } from "../../app/changeFollowingStore";
import { type EntityCache, entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { PresenceStatus } from "../../generated/bindings";
import { presenceStatus } from "../../ipc/collaboration";
import { hasHost } from "../../ipc/host";
import { samePresence } from "./presenceModel";

/** A presence reading with the time it arrived (`Date.now()`), from which ages count on. */
export interface PresenceReading {
  presence: PresenceStatus | null;
  readAt: number;
}

/**
 * The presence of one specification for every view of this window (SPEC-018 §7.7): one
 * `presence_status` reading per `PresenceChanged` notice of it, however many views show it, held
 * only while a view is attached, so a later view starts from a new reading. A reading equal to the
 * held one keeps the held object (and its time), so its views do not render again.
 */
class SpecificationPresence extends ChangeFollowingStore<{ reading: PresenceReading | null }> {
  private following = false;

  constructor(
    cache: EntityCache,
    private readonly specificationId: string,
  ) {
    super(cache, { reading: null });
  }

  protected follow(refresh: () => void): () => void {
    this.following = true;
    const stop = this.cache.subscribe(entityKeys.presence(this.specificationId), refresh);
    return () => {
      stop();
      this.following = false;
      this.view = { reading: null };
    };
  }

  protected async read(): Promise<void> {
    let presence: PresenceStatus | null;
    try {
      presence = await presenceStatus(this.specificationId);
    } catch {
      // Presence is advisory: a failed reading shows nobody as present.
      presence = null;
    }
    if (!this.following) return;
    const held = this.view.reading;
    if (held !== null && samePresence(held.presence, presence)) return;
    this.set({ reading: { presence, readAt: Date.now() } });
  }
}

const stores = new WeakMap<EntityCache, Map<string, SpecificationPresence>>();

/** The window's presence of `specificationId`: every view of it shares one store through the cache. */
function presenceOf(cache: EntityCache, specificationId: string): SpecificationPresence {
  let specifications = stores.get(cache);
  if (specifications === undefined) {
    specifications = new Map();
    stores.set(cache, specifications);
  }
  let store = specifications.get(specificationId);
  if (store === undefined) {
    store = new SpecificationPresence(cache, specificationId);
    specifications.set(specificationId, store);
  }
  return store;
}

const unsubscribed = (): (() => void) => () => undefined;
const noReading = (): PresenceReading | null => null;

/**
 * Who is present in `specificationId` now (SPEC-018 §7.7), from the core's memory
 * (`presence_status`), read again on each `PresenceChanged` notice of it. `null` while it is not
 * shared now, the link is not connected, or the reading failed: presence is advisory, so a failed
 * reading shows nobody as present. The presence consumers (avatars, the people lists, the code
 * context, the thread's participants, the cooking and typing lines) share one reading; nothing
 * else re-renders on a presence notice.
 */
export function usePresence(specificationId: string | null): PresenceStatus | null {
  return usePresenceReading(specificationId)?.presence ?? null;
}

/**
 * {@link usePresence} with the time of the reading, for consumers that count an agent turn's age
 * on locally from the `elapsed_ms` it was read with (REQ-117.5). `null` until read.
 */
export function usePresenceReading(specificationId: string | null): PresenceReading | null {
  const { cache, ready } = useWorkbenchData();
  const store = specificationId === null || !hasHost() ? null : presenceOf(cache, specificationId);
  const reading = useSyncExternalStore(
    store?.subscribe ?? unsubscribed,
    store === null ? noReading : () => store.getSnapshot().reading,
  );
  useEffect(() => {
    if (!ready || store === null) return;
    return store.attach();
  }, [ready, store]);
  return reading;
}
