import type { EntityCache } from "../../app/entityCache";
import type { ChangeNotice, RecoveryAction, RecoveryBlocker } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { discardCreation, recoveryBlockers, resolveSourceOperation } from "../../ipc/recovery";
import { type RecoveryRequest, recoveryRequest } from "./recoveryModel";

/** The host calls of recovery; replaced in tests. */
export interface RecoveryApi {
  blockers: () => Promise<RecoveryBlocker[]>;
  perform: (request: RecoveryRequest) => Promise<void>;
}

const hostApi: RecoveryApi = {
  blockers: recoveryBlockers,
  perform: (request) =>
    request.kind === "discard"
      ? discardCreation(request.operationId)
      : resolveSourceOperation(request.operationId, request.action),
};

/** What every view of this window's blockers shows. */
export interface RecoveryView {
  /** The blockers as last read; `null` until the first read finished. */
  blockers: readonly RecoveryBlocker[] | null;
  /** Why the blockers could not be read; the blockers last read stay shown. */
  loadFailure: string | null;
  /** Operations with a confirmed action in flight: one action at a time per operation. */
  resolving: ReadonlySet<string>;
  /** The core's reason an action was refused or failed, by operation; the blocker stays. */
  actionFailures: ReadonlyMap<string, string>;
}

const emptyView: RecoveryView = {
  blockers: null,
  loadFailure: null,
  resolving: new Set(),
  actionFailures: new Map(),
};

/** Whether a notice may change the blockers: a specification's recovery, the catalog (a project's creations) or missed notices. */
function concernsRecovery(notice: ChangeNotice): boolean {
  const { kind } = notice;
  return kind === "Resync" || "RecoveryChanged" in kind || "CatalogChanged" in kind;
}

/**
 * This window's recovery blockers (`RecoveryBlockers.swift`). It reads every blocker while a view
 * is attached and again on `RecoveryChanged`, `CatalogChanged` and a resynchronization, so a
 * blocker disappears as soon as the core settles it, whoever caused that; reads are coalesced and
 * nothing polls. An action is sent only after the person confirmed it and only when the blocker as
 * displayed offers it. Its outcome is what the core reports: a refusal keeps the blocker with the
 * core's reason, and the blockers are read again either way, so success is never inferred from the
 * call returning or from time passing. Reading touches no file and starts no provider.
 */
export class RecoveryBlockers {
  private view: RecoveryView = emptyView;
  private readonly listeners = new Set<() => void>();
  private attached = 0;
  private detach: (() => void) | null = null;
  private reading: Promise<void> | null = null;
  private repeat = false;

  constructor(
    private readonly cache: EntityCache,
    private readonly api: RecoveryApi = hostApi,
  ) {}

  readonly getSnapshot = (): RecoveryView => this.view;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Starts following the change feed while a view is mounted; returns the release. */
  attach(): () => void {
    this.attached += 1;
    if (this.attached === 1) {
      this.detach = this.cache.observeNotices((notices) => {
        if (notices.some(concernsRecovery)) void this.refresh();
      });
      void this.refresh();
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.attached -= 1;
      if (this.attached === 0) {
        this.detach?.();
        this.detach = null;
      }
    };
  }

  /** Reads the blockers again, coalescing with a read in flight. */
  refresh(): Promise<void> {
    if (this.reading !== null) {
      this.repeat = true;
      return this.reading;
    }
    const reading: Promise<void> = this.readUntilCurrent().finally(() => {
      if (this.reading === reading) this.reading = null;
    });
    this.reading = reading;
    return reading;
  }

  private async readUntilCurrent(): Promise<void> {
    let again = true;
    while (again) {
      this.repeat = false;
      try {
        this.set({ blockers: await this.api.blockers(), loadFailure: null });
      } catch (error: unknown) {
        this.set({ loadFailure: describeFailure(error) });
      }
      again = this.repeat;
    }
    // Cleared here rather than when the promise settles, so a refresh asked for between the last
    // read and that settling starts a read instead of joining one that is over.
    this.reading = null;
  }

  /**
   * Sends the person's confirmed `action` for `blocker` and reads the blockers again; the
   * operation counts as resolving until that read settled. Returns whether the action was sent:
   * `false` when the blocker does not offer the action or an action for its operation is in flight.
   */
  async resolve(blocker: RecoveryBlocker, action: RecoveryAction): Promise<boolean> {
    const request = recoveryRequest(blocker, action);
    if (request === null || this.view.resolving.has(request.operationId)) return false;
    const { operationId } = request;
    this.set({ resolving: withMember(this.view.resolving, operationId, true) });
    try {
      await this.api.perform(request);
      this.set({ actionFailures: withEntry(this.view.actionFailures, operationId, null) });
    } catch (error: unknown) {
      this.set({ actionFailures: withEntry(this.view.actionFailures, operationId, describeFailure(error)) });
    }
    try {
      await this.refresh();
    } finally {
      this.set({ resolving: withMember(this.view.resolving, operationId, false) });
    }
    return true;
  }

  private set(change: Partial<RecoveryView>): void {
    this.view = { ...this.view, ...change };
    for (const listener of [...this.listeners]) listener();
  }
}

function withMember(set: ReadonlySet<string>, key: string, present: boolean): ReadonlySet<string> {
  const next = new Set(set);
  if (present) next.add(key);
  else next.delete(key);
  return next;
}

function withEntry(
  map: ReadonlyMap<string, string>,
  key: string,
  value: string | null,
): ReadonlyMap<string, string> {
  if (value === null && !map.has(key)) return map;
  const next = new Map(map);
  if (value === null) next.delete(key);
  else next.set(key, value);
  return next;
}

const stores = new WeakMap<EntityCache, RecoveryBlockers>();

/** The window's blockers: every view shares one store through the window's cache. */
export function recoveryStoreFor(cache: EntityCache): RecoveryBlockers {
  let store = stores.get(cache);
  if (store === undefined) {
    store = new RecoveryBlockers(cache);
    stores.set(cache, store);
  }
  return store;
}

/** No window data yet: nothing to show. */
export const noRecovery: RecoveryView = emptyView;
