import { type EntityCache, entityKeys } from "../../app/entityCache";
import type {
  AgentRun,
  EditingActivity,
  EditingJob,
  EditingMode,
  EditingOptions,
} from "../../generated/bindings";
import {
  cancelQueuedEdit,
  editingActivity,
  editingDispatchFailure,
  nextWorkerContext,
  pauseEditingQueue,
  reorderEditingQueue,
  reviseQueuedEdit,
  resumeEditingQueue,
  runQueuedEditNow,
  saveSpecificationEditingOptions,
  selectEditingMode,
} from "../../ipc/editingActivity";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";

/** The commands and reads the store makes of the host; tests replace them. */
export interface EditingApi {
  activity: (specificationId: string) => Promise<EditingActivity>;
  dispatchFailure: (specificationId: string) => Promise<string | null>;
  saveOptions: (
    specificationId: string,
    options: EditingOptions | null,
    revision: number,
  ) => Promise<EditingActivity>;
  selectMode: (specificationId: string, mode: EditingMode, revision: number) => Promise<EditingActivity>;
  pause: (specificationId: string, revision: number) => Promise<EditingActivity>;
  resume: (
    specificationId: string,
    revision: number,
    continueAfterFailure: boolean,
  ) => Promise<EditingActivity>;
  reorder: (specificationId: string, revision: number, jobIds: readonly string[]) => Promise<EditingActivity>;
  cancel: (jobId: string, version: number) => Promise<unknown>;
  runNow: (jobId: string, version: number) => Promise<AgentRun>;
  nextContext: (specificationId: string, revision: number, compact: boolean) => Promise<EditingActivity>;
  revise: (
    jobId: string,
    version: number,
    queueRevision: number,
    newId: string,
    instruction: string,
    requires: string | null,
  ) => Promise<EditingActivity>;
  stop: (runId: string) => Promise<unknown>;
}

const hostApi: EditingApi = {
  activity: editingActivity,
  dispatchFailure: editingDispatchFailure,
  saveOptions: saveSpecificationEditingOptions,
  selectMode: selectEditingMode,
  pause: pauseEditingQueue,
  resume: resumeEditingQueue,
  reorder: reorderEditingQueue,
  cancel: cancelQueuedEdit,
  runNow: runQueuedEditNow,
  nextContext: nextWorkerContext,
  revise: reviseQueuedEdit,
  stop: stopAgent,
};

/** What a specification's editing activity shows: the core's snapshot and what went wrong around it. */
export interface EditingView {
  /** The last snapshot the core returned; `null` until the first read. */
  activity: EditingActivity | null;
  /** Why the dispatcher stopped without recording a pause (memory only), or `null`. */
  dispatchFailure: string | null;
  /** Why the last read failed; the previous snapshot stays shown and the next notice reads again. */
  loadFailure: string | null;
  /** Why the last command failed. */
  commandFailure: string | null;
  /** A command is in flight; controls stay disabled meanwhile, as in the native app. */
  busy: boolean;
}

/** The view of a specification nothing was read for. */
export const noEditing: EditingView = {
  activity: null,
  dispatchFailure: null,
  loadFailure: null,
  commandFailure: null,
  busy: false,
};

/**
 * One specification's editing activity, shared by every view of it in a window (the Activity
 * popover, the composers' receipts, the badges, Settings). It reads the core's snapshot while any
 * view is attached and again whenever the change feed announces an editing change, a change of one
 * of its requests' runs, or a recovery change; reads are coalesced, so a notice during a read
 * causes exactly one more read and a view is never older than the last notice. Nothing polls and a
 * read starts no provider. Commands send the revision or version of the snapshot shown, run one at
 * a time, and show the core's answer without guessing the outcome.
 */
export class SpecificationEditing {
  private view: EditingView = noEditing;
  private readonly listeners = new Set<() => void>();
  private attached = 0;
  private detach: (() => void) | null = null;
  private reading: Promise<void> | null = null;
  private repeat = false;

  constructor(
    readonly specificationId: string,
    private readonly cache: EntityCache,
    private readonly api: EditingApi = hostApi,
  ) {}

  /** The current view; replaced, never mutated, so it works as an external store snapshot. */
  readonly getSnapshot = (): EditingView => this.view;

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
      const id = this.specificationId;
      const stopEditing = this.cache.subscribe(entityKeys.editing(id), this.noticed);
      const stopRecovery = this.cache.subscribe(entityKeys.recovery(id), this.noticed);
      const stopRuns = this.cache.observeNotices((notices) => {
        const runIds = new Set((this.view.activity?.jobs ?? []).map((job) => job.run.run_id));
        const changed = notices.some((notice) => {
          const { kind } = notice;
          return typeof kind === "object" && "RunChanged" in kind && runIds.has(kind.RunChanged.run_id);
        });
        if (changed) this.noticed();
      });
      this.detach = () => {
        stopEditing();
        stopRecovery();
        stopRuns();
      };
    }
    // A view attached later than the first still shows what was read; a read confirms it.
    void this.refresh();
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

  private readonly noticed = (): void => {
    void this.refresh();
  };

  /** Reads the snapshot again, coalescing with a read in flight. */
  refresh(): Promise<void> {
    if (this.reading !== null) {
      this.repeat = true;
      return this.reading;
    }
    const reading = this.readUntilCurrent().finally(() => {
      this.reading = null;
    });
    this.reading = reading;
    return reading;
  }

  private async readUntilCurrent(): Promise<void> {
    let again = true;
    while (again) {
      this.repeat = false;
      try {
        const [activity, dispatchFailure] = await Promise.all([
          this.api.activity(this.specificationId),
          this.api.dispatchFailure(this.specificationId),
        ]);
        this.adopt(activity, { dispatchFailure, loadFailure: null });
      } catch (error: unknown) {
        this.set({ loadFailure: describeFailure(error) });
      }
      again = this.repeatRequested();
    }
  }

  /** A notice arrived during the read that just ended. */
  private repeatRequested(): boolean {
    return this.repeat;
  }

  /** Shows a snapshot unless it is older than the one shown (a slow read overtaken by a command). */
  private adopt(activity: EditingActivity, rest: Partial<EditingView> = {}): void {
    const held = this.view.activity;
    if (held !== null && activity.revision < held.revision) {
      this.set(rest);
      return;
    }
    this.set({ activity, ...rest });
  }

  private set(change: Partial<EditingView>): void {
    this.view = { ...this.view, ...change };
    for (const listener of [...this.listeners]) listener();
  }

  dismissCommandFailure(): void {
    this.set({ commandFailure: null });
  }

  /**
   * Runs one command at a time. `operation` receives the snapshot shown (for its revision) and
   * returns the snapshot the core computed, or nothing where the core returns nothing. A failure is
   * shown as the core's message, and the snapshot is read again either way so that a stale
   * revision or a command that took effect before it failed is reconciled.
   */
  private async command(
    operation: (shown: EditingActivity) => Promise<EditingActivity | undefined>,
  ): Promise<boolean> {
    const shown = this.view.activity;
    if (shown === null || this.view.busy) return false;
    this.set({ busy: true, commandFailure: null });
    let succeeded = false;
    try {
      const result = await operation(shown);
      if (result !== undefined) this.adopt(result);
      succeeded = true;
    } catch (error: unknown) {
      this.set({ commandFailure: describeFailure(error) });
    }
    try {
      await this.refresh();
    } finally {
      this.set({ busy: false });
    }
    return succeeded;
  }

  /** Selects the agent mode; the core applies it when existing editing work settles. */
  selectMode(mode: EditingMode): Promise<boolean> {
    return this.command((shown) => this.api.selectMode(this.specificationId, mode, shown.revision));
  }

  pause(): Promise<boolean> {
    return this.command((shown) => this.api.pause(this.specificationId, shown.revision));
  }

  /** Resumes the queue; `continueAfterFailure` skips the ended requests that hold it. */
  resume(continueAfterFailure = false): Promise<boolean> {
    return this.command((shown) =>
      this.api.resume(this.specificationId, shown.revision, continueAfterFailure),
    );
  }

  /** Puts the waiting requests in this order. */
  reorder(order: readonly string[]): Promise<boolean> {
    return this.command((shown) => this.api.reorder(this.specificationId, shown.revision, order));
  }

  /** Saves the specification's own options, or `null` to use the app defaults again. */
  saveOptions(options: EditingOptions | null): Promise<boolean> {
    return this.command((shown) => this.api.saveOptions(this.specificationId, options, shown.revision));
  }

  /** Fresh or Compact for the next submitted worker request. */
  nextContext(compact: boolean): Promise<boolean> {
    return this.command((shown) => this.api.nextContext(this.specificationId, shown.revision, compact));
  }

  /** Removes a waiting request. */
  remove(job: EditingJob): Promise<boolean> {
    return this.command(async () => {
      await this.api.cancel(job.job_id, job.version);
      return undefined;
    });
  }

  /** Starts a waiting Sequential request now; the caller has confirmed the warning. */
  runNow(job: EditingJob): Promise<boolean> {
    return this.command(async () => {
      await this.api.runNow(job.job_id, job.version);
      return undefined;
    });
  }

  /** Stops the request's running turn; the outcome arrives as a run change. */
  stop(job: EditingJob): Promise<boolean> {
    return this.command(async () => {
      await this.api.stop(job.run.run_id);
      return undefined;
    });
  }

  /** Supersedes a request with a revised one under `newId`; resolves true when the core took it. */
  revise(job: EditingJob, instruction: string, requires: string | null, newId: string): Promise<boolean> {
    return this.command((shown) =>
      this.api.revise(job.job_id, job.version, shown.revision, newId, instruction, requires),
    );
  }
}

/** The editing activities of one window, one per specification, created when first asked for. */
export class EditingStore {
  private readonly models = new Map<string, SpecificationEditing>();

  constructor(
    private readonly cache: EntityCache,
    private readonly api: EditingApi = hostApi,
  ) {}

  of(specificationId: string): SpecificationEditing {
    let model = this.models.get(specificationId);
    if (model === undefined) {
      model = new SpecificationEditing(specificationId, this.cache, this.api);
      this.models.set(specificationId, model);
    }
    return model;
  }
}

const stores = new WeakMap<EntityCache, EditingStore>();

/** The window's store: every view of a specification's activity shares one model through its cache. */
export function editingStoreFor(cache: EntityCache): EditingStore {
  let store = stores.get(cache);
  if (store === undefined) {
    store = new EditingStore(cache);
    stores.set(cache, store);
  }
  return store;
}
