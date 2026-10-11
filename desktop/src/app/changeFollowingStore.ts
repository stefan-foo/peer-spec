import type { ChangeNotice } from "../generated/bindings";
import type { EntityCache } from "./entityCache";

/**
 * The skeleton of a window store that shows what the core says and follows the change feed: an
 * external-store view (`subscribe`, `getSnapshot`), a ref-counted `attach` that follows the feed
 * only while a view is mounted, and coalesced reads. A notice during a read causes exactly one
 * more read, so a view is never older than the last notice. Nothing polls.
 *
 * A subclass supplies how it follows the feed (`follow`) and one read (`read`), which shows its
 * own failures; a read that rejects is a bug of the subclass.
 */
export abstract class ChangeFollowingStore<View> {
  protected view: View;
  private readonly listeners = new Set<() => void>();
  private attached = 0;
  private detach: (() => void) | null = null;
  private reading: Promise<void> | null = null;
  private repeat = false;

  protected constructor(
    protected readonly cache: EntityCache,
    initial: View,
  ) {
    this.view = initial;
  }

  /** The current view; replaced, never mutated, so it works as an external store snapshot. */
  readonly getSnapshot = (): View => this.view;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /**
   * Follows the change feed and calls `refresh` for what may change the view; returns the stop.
   * Called when the first view attaches.
   */
  protected abstract follow(refresh: () => void): () => void;

  /** One read of the core, showing its result or its failure. */
  protected abstract read(): Promise<void>;

  /** Follows the change feed while a view is mounted and reads once at the first; returns the release. */
  attach(): () => void {
    this.attached += 1;
    if (this.attached === 1) {
      this.detach = this.follow(() => {
        void this.refresh();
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

  /** Follows the notices of the window's cache that `concerns` accepts. */
  protected followNotices(concerns: (notice: ChangeNotice) => boolean, refresh: () => void): () => void {
    return this.cache.observeNotices((notices) => {
      if (notices.some(concerns)) refresh();
    });
  }

  /** Reads again, coalescing with a read in flight. */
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
      await this.read();
      again = this.repeat;
    }
    // Cleared here rather than when the promise settles, so a refresh asked for between the last
    // read and that settling starts a read instead of joining one that is over.
    this.reading = null;
  }

  protected set(change: Partial<View>): void {
    this.view = { ...this.view, ...change };
    for (const listener of [...this.listeners]) listener();
  }
}
