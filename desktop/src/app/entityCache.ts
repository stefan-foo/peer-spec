import type { ChangeKind, ChangeNotice, ProviderKind, SettingsArea } from "../generated/bindings";

/**
 * A small versioned cache of command snapshots, keyed by core identities (T2.3, design §7.2).
 *
 * Commands return snapshots; change notices say which snapshot is out of date. The cache keeps
 * each snapshot with the version the core reported for it and the newest version notices
 * announced, and tells subscribers when their entry became stale so they refetch. It holds no
 * domain rules: versions are compared only as the core defines them (numbers grow, revisions are
 * digests that either match or not).
 *
 * One cache per window. Not reactive by itself; hooks subscribe to the keys they show.
 */

/** A committed version: a counter that only grows, or a content digest. */
export type EntityVersion = number | string;

/** What a change notice invalidates. */
export type NoticeEffect =
  // One entity changed; `version` is the committed version a refetch returns at least, or
  // `null` when the notice carries none.
  | { kind: "entity"; key: string; version: EntityVersion | null }
  // Notices were missed: every entry is stale.
  | { kind: "resync" }
  // Nothing cached depends on this notice.
  | { kind: "none" };

/** Keys of the entities this window caches. */
export const entityKeys = {
  catalog: "catalog",
  collaboration: "collaboration",
  documents: (specificationId: string) => `documents:${specificationId}`,
  document: (specificationId: string, relativePath: string) => `document:${specificationId}:${relativePath}`,
  conversation: (conversationId: string) => `conversation:${conversationId}`,
  /**
   * Any discussion changed. A discussion list cannot name the discussions it does not hold yet (a
   * new one, one that left a filter), so every `ConversationChanged` notice also marks this entry,
   * and `DiscussionGroupChanged` marks it alone.
   */
  conversations: "conversations",
  run: (runId: string) => `run:${runId}`,
  /** A discussion's follow-ups, the messages waiting for its turn to end. */
  followUps: (conversationId: string) => `follow-ups:${conversationId}`,
  editing: (specificationId: string) => `editing:${specificationId}`,
  recovery: (specificationId: string) => `recovery:${specificationId}`,
  /** A specification's sharing: the host's share and the guest's replica of it, which one change notice covers. */
  sharing: (specificationId: string) => `sharing:${specificationId}`,
  /**
   * Any hosted specification's join requests (SPEC-018 REQ-111.8): every `ShareChanged` notice also
   * marks this entry, so the window reads `pending_join_counts` once per notice instead of every
   * specification's share status.
   */
  joinRequests: "join-requests",
  /**
   * Any specification's sharing: marked once per batch with a `ShareChanged` notice, for what
   * depends on another specification's sharing (the read-only copy of a joined specification).
   */
  anySharing: "any-sharing",
  /**
   * A specification's presence, held in memory by the core. Its versions start again with a new
   * session or link, so a notice's version cannot order snapshots across them.
   */
  presence: (specificationId: string) => `presence:${specificationId}`,
  /** One area of the saved settings; any window's save makes it stale. */
  settings: (area: SettingsArea) => `settings:${area}`,
  /** One provider's account limits, held in memory by the core: a refresh or a run's limit event changes them. */
  providerLimits: (provider: ProviderKind) => `provider-limits:${provider}`,
  /** The latest provider setup, held in memory by the core: a discovery or one provider's read again changes it. */
  agentSetup: "agent-setup",
  /** Optional application screenshot requests, held in memory by the core. */
  appViews: "app-views",
} as const;

/** Maps a change notice to the cached entity it invalidates. */
export function noticeEffect(kind: ChangeKind): NoticeEffect {
  if (kind === "Resync") {
    return { kind: "resync" };
  }
  if ("AgentSetupChanged" in kind) {
    return { kind: "entity", key: entityKeys.agentSetup, version: null };
  }
  if ("AppViewRequested" in kind) {
    return { kind: "entity", key: entityKeys.appViews, version: null };
  }
  if ("CollaborationChanged" in kind) {
    return { kind: "entity", key: entityKeys.collaboration, version: null };
  }
  if ("CatalogChanged" in kind) {
    return { kind: "entity", key: entityKeys.catalog, version: kind.CatalogChanged.generation };
  }
  if ("DocumentChanged" in kind) {
    const { specification_id, relative_path, revision } = kind.DocumentChanged;
    return { kind: "entity", key: entityKeys.document(specification_id, relative_path), version: revision };
  }
  if ("ConversationChanged" in kind) {
    const { conversation_id, version } = kind.ConversationChanged;
    return { kind: "entity", key: entityKeys.conversation(conversation_id), version };
  }
  if ("RunChanged" in kind) {
    return { kind: "entity", key: entityKeys.run(kind.RunChanged.run_id), version: kind.RunChanged.version };
  }
  if ("FollowUpsChanged" in kind) {
    const { conversation_id, version } = kind.FollowUpsChanged;
    return { kind: "entity", key: entityKeys.followUps(conversation_id), version };
  }
  if ("EditingChanged" in kind) {
    const { specification_id, revision } = kind.EditingChanged;
    return { kind: "entity", key: entityKeys.editing(specification_id), version: revision };
  }
  if ("RecoveryChanged" in kind) {
    return { kind: "entity", key: entityKeys.recovery(kind.RecoveryChanged.specification_id), version: null };
  }
  if ("ShareChanged" in kind) {
    return { kind: "entity", key: entityKeys.sharing(kind.ShareChanged.specification_id), version: null };
  }
  if ("PresenceChanged" in kind) {
    return { kind: "entity", key: entityKeys.presence(kind.PresenceChanged.specification_id), version: null };
  }
  if ("DiscussionGroupChanged" in kind) {
    // What a discussion needs is part of the lists' rows, not of a discussion snapshot.
    return { kind: "entity", key: entityKeys.conversations, version: null };
  }
  if ("SettingsChanged" in kind) {
    return { kind: "entity", key: entityKeys.settings(kind.SettingsChanged.area), version: null };
  }
  if ("ProviderLimitsChanged" in kind) {
    return {
      kind: "entity",
      key: entityKeys.providerLimits(kind.ProviderLimitsChanged.provider),
      version: null,
    };
  }
  // `OperationSettled` reports a command's outcome, which its own call also returns. A steered
  // follow-up shows its delivery through `FollowUpsChanged`, so `SteeringChanged` has no reader.
  return { kind: "none" };
}

interface Entry {
  value: unknown;
  version: EntityVersion;
  stale: boolean;
}

/** Whether a snapshot at `held` is older than the `announced` committed version. */
function isBehind(held: EntityVersion, announced: EntityVersion): boolean {
  if (typeof held === "number" && typeof announced === "number") {
    return held < announced;
  }
  return held !== announced;
}

/** A cached snapshot and whether a notice has made it stale. */
export interface CachedEntity<T> {
  value: T;
  version: EntityVersion;
  stale: boolean;
}

export class EntityCache {
  private readonly entries = new Map<string, Entry>();
  // The newest version a notice announced per key, kept for snapshots still in flight.
  private readonly announced = new Map<string, EntityVersion>();
  private readonly listeners = new Map<string, Set<() => void>>();
  private readonly noticeObservers = new Set<(notices: readonly ChangeNotice[]) => void>();
  private resyncs = 0;

  /**
   * A token to take before requesting a snapshot and pass to {@link store}: a snapshot requested
   * before a resynchronization is stale when it arrives.
   */
  requestToken(): number {
    return this.resyncs;
  }

  /** The cached snapshot under `key`, if any. */
  read<T>(key: string): CachedEntity<T> | undefined {
    const entry = this.entries.get(key);
    return entry === undefined
      ? undefined
      : { value: entry.value as T, version: entry.version, stale: entry.stale };
  }

  /**
   * Stores a snapshot the core returned at `version`. A snapshot older than the one held is
   * ignored (a slow response overtaken by a newer one). The stored snapshot is stale at once when
   * a notice already announced a newer version, or a resynchronization happened after `token`.
   * Returns whether the snapshot was kept.
   */
  store(key: string, value: unknown, version: EntityVersion, token: number): boolean {
    const held = this.entries.get(key);
    if (
      held !== undefined &&
      typeof held.version === "number" &&
      typeof version === "number" &&
      version < held.version
    ) {
      return false;
    }
    const announced = this.announced.get(key);
    const stale = token !== this.resyncs || (announced !== undefined && isBehind(version, announced));
    this.entries.set(key, { value, version, stale });
    return true;
  }

  /**
   * Calls `observer` with every batch of notices, for what no single entity key can say (a run
   * finishing anywhere in the app, whichever discussion shows it). Returns the unsubscribe.
   */
  observeNotices(observer: (notices: readonly ChangeNotice[]) => void): () => void {
    this.noticeObservers.add(observer);
    return () => {
      this.noticeObservers.delete(observer);
    };
  }

  /** Applies notices in sequence order and notifies the subscribers of every entry they made stale. */
  apply(notices: readonly ChangeNotice[]): void {
    for (const observer of [...this.noticeObservers]) observer(notices);
    const invalidated = new Set<string>();
    for (const notice of notices) {
      const effect = noticeEffect(notice.kind);
      if (effect.kind === "resync") {
        this.resyncs += 1;
        this.announced.clear();
        for (const [key, entry] of this.entries) {
          entry.stale = true;
          invalidated.add(key);
        }
        // Subscribers without a stored entry (a first load in flight) refetch too.
        for (const key of this.listeners.keys()) {
          invalidated.add(key);
        }
      } else if (effect.kind === "entity") {
        if (typeof notice.kind === "object" && "DocumentChanged" in notice.kind) {
          invalidated.add(entityKeys.documents(notice.kind.DocumentChanged.specification_id));
        }
        if (this.invalidate(effect.key, effect.version)) {
          invalidated.add(effect.key);
        }
        if (typeof notice.kind === "object" && "ConversationChanged" in notice.kind) {
          // Not versioned: the list is refetched for every discussion change.
          invalidated.add(entityKeys.conversations);
        }
        if (typeof notice.kind === "object" && "ShareChanged" in notice.kind) {
          invalidated.add(entityKeys.joinRequests);
          invalidated.add(entityKeys.anySharing);
        }
      }
    }
    for (const key of invalidated) {
      for (const listener of [...(this.listeners.get(key) ?? [])]) {
        listener();
      }
    }
  }

  /**
   * Marks the entry under `key` stale and notifies its subscribers without a notice: a refresh the
   * user asked for, which must reach every view of the entry even when the change feed has ended.
   */
  refresh(key: string): void {
    const entry = this.entries.get(key);
    if (entry !== undefined) {
      entry.stale = true;
    }
    for (const listener of [...(this.listeners.get(key) ?? [])]) {
      listener();
    }
  }

  /** Calls `listener` whenever the entry under `key` becomes stale. Returns the unsubscribe. */
  subscribe(key: string, listener: () => void): () => void {
    let listeners = this.listeners.get(key);
    if (listeners === undefined) {
      listeners = new Set();
      this.listeners.set(key, listeners);
    }
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
      if (listeners.size === 0) {
        this.listeners.delete(key);
      }
    };
  }

  private invalidate(key: string, version: EntityVersion | null): boolean {
    if (version !== null) {
      const announced = this.announced.get(key);
      if (
        announced === undefined ||
        typeof announced !== "number" ||
        typeof version !== "number" ||
        version > announced
      ) {
        this.announced.set(key, version);
      }
    }
    const entry = this.entries.get(key);
    if (entry === undefined) {
      // A load in flight is checked against the announced version when it is stored. A view that
      // reads its snapshot itself and never stores it (a discussion's transcript) holds no entry:
      // it only subscribes, and the notice is its signal to read again.
      return this.listeners.has(key);
    }
    if (version !== null && !isBehind(entry.version, version)) {
      return false;
    }
    entry.stale = true;
    return true;
  }
}
