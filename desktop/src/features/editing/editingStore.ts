import { ChangeFollowingStore } from "../../app/changeFollowingStore";
import { type EntityCache, entityKeys } from "../../app/entityCache";
import type { EditingActivity, EditingJob, EditingMode, EditingOptions } from "../../generated/bindings";
import {
  cancelQueuedEdit,
  editingActivity,
  editingDispatchFailure,
  nextWorkerContext,
  pauseEditingQueue,
  retryEditingJob,
  reviseQueuedEdit,
  resumeEditingQueue,
  saveSpecificationAutomaticEditApproval,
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
  saveAutoAccept: (
    specificationId: string,
    value: boolean | null,
    revision: number,
  ) => Promise<EditingActivity>;
  selectMode: (specificationId: string, mode: EditingMode, revision: number) => Promise<EditingActivity>;
  pause: (specificationId: string, revision: number) => Promise<EditingActivity>;
  resume: (
    specificationId: string,
    revision: number,
    continueAfterFailure: boolean,
  ) => Promise<EditingActivity>;
  cancel: (jobId: string, version: number) => Promise<unknown>;
  nextContext: (specificationId: string, revision: number, compact: boolean) => Promise<EditingActivity>;
  retry: (jobId: string, version: number, newId: string) => Promise<EditingActivity>;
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
  saveAutoAccept: saveSpecificationAutomaticEditApproval,
  selectMode: selectEditingMode,
  pause: pauseEditingQueue,
  resume: resumeEditingQueue,
  cancel: cancelQueuedEdit,
  nextContext: nextWorkerContext,
  retry: retryEditingJob,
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
export class SpecificationEditing extends ChangeFollowingStore<EditingView> {
  constructor(
    readonly specificationId: string,
    cache: EntityCache,
    private readonly api: EditingApi = hostApi,
  ) {
    super(cache, noEditing);
  }

  protected follow(refresh: () => void): () => void {
    const id = this.specificationId;
    const stopEditing = this.cache.subscribe(entityKeys.editing(id), refresh);
    const stopRecovery = this.cache.subscribe(entityKeys.recovery(id), refresh);
    const stopDefaults = this.cache.subscribe(entityKeys.settings("AgentEdits"), refresh);
    const stopRuns = this.followNotices((notice) => {
      const { kind } = notice;
      if (typeof kind !== "object" || !("RunChanged" in kind)) return false;
      const runId = kind.RunChanged.run_id;
      return (this.view.activity?.jobs ?? []).some((job) => job.run.run_id === runId);
    }, refresh);
    return () => {
      stopEditing();
      stopRecovery();
      stopDefaults();
      stopRuns();
    };
  }

  protected async read(): Promise<void> {
    try {
      const [activity, dispatchFailure] = await Promise.all([
        this.api.activity(this.specificationId),
        this.api.dispatchFailure(this.specificationId),
      ]);
      this.adopt(activity, { dispatchFailure, loadFailure: null });
    } catch (error: unknown) {
      this.set({ loadFailure: describeFailure(error) });
    }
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

  /** Saves the specification's own options, or `null` to use the app defaults again. */
  saveOptions(options: EditingOptions | null): Promise<boolean> {
    return this.command((shown) => this.api.saveOptions(this.specificationId, options, shown.revision));
  }

  /** Saves the specification's own "Auto-accept edits", or `null` to follow the app default again. */
  setAutoAccept(value: boolean | null): Promise<boolean> {
    return this.command((shown) => this.api.saveAutoAccept(this.specificationId, value, shown.revision));
  }

  /** Chooses the context One session gives its next request: compacted, or fresh. */
  chooseNextContext(compact: boolean): Promise<boolean> {
    return this.command((shown) => this.api.nextContext(this.specificationId, shown.revision, compact));
  }

  /**
   * Removes a waiting request before it starts, or skips one settled blocker while keeping the
   * queue paused. The core preserves its posted comment and run history.
   */
  remove(job: EditingJob): Promise<boolean> {
    return this.command(() => this.api.cancel(job.job_id, job.version).then(() => undefined));
  }

  /**
   * Edit on a waiting request: `takeBack` is the composer's take-back of the request into its
   * draft (`take_back_queued_edit`), run as one of this store's commands so the list stays
   * disabled meanwhile and is read again after. The composer shows its own failure; resolves
   * whether the request was taken back.
   */
  async takeBack(takeBack: () => Promise<boolean>): Promise<boolean> {
    let taken = false;
    const ran = await this.command(async () => {
      taken = await takeBack();
      return undefined;
    });
    return ran && taken;
  }

  /**
   * Runs a request that ended without a result again under a new id (the core's `can_retry`):
   * the same input at the same place, and the queue resumes when nothing else holds it.
   */
  retry(job: EditingJob, newId: string = crypto.randomUUID()): Promise<boolean> {
    return this.command(() => this.api.retry(job.job_id, job.version, newId));
  }

  /** Stops the request's running turn; the outcome arrives as a run change. */
  stop(job: EditingJob): Promise<boolean> {
    return this.command(() => this.api.stop(job.run.run_id).then(() => undefined));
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
