import type { ViewerPrivateState } from "../../generated/bindings";
import { pluginPrivateState, savePluginPrivateState, type PrivateStateTarget } from "../../ipc/plugins";

// A frame can disappear before its writes finish. A newly mounted reader in this
// window waits for the original document's accepted snapshots before reading it.
// A different window is still protected by the core's compare-and-swap.
const finishing = new Map<string, Promise<void>>();

// Recovery is limited to this window. A fresh, authorized read of the same
// document revision must succeed before any unsaved copy can be returned.
const interrupted = new Map<string, { value: string; revision: string }>();
const recoveryLimit = 4;
type ReadSnapshot = ViewerPrivateState & { unsaved?: string };

export class PrivateViewerData {
  private readonly key: string;
  private version: string | null | undefined;
  private changing = false;
  private recovered: { value: string; revision: string } | undefined;
  private current: Promise<{ version: string }> | undefined;
  private next: string | undefined;

  constructor(
    readonly scope: string,
    private readonly target: PrivateStateTarget,
  ) {
    this.key = JSON.stringify([
      target.plugin_id,
      target.checksum,
      target.private_installation,
      target.specification_id,
      target.path,
    ]);
  }

  async read(): Promise<ReadSnapshot> {
    this.requireIdle();
    this.changing = true;
    this.version = undefined;
    try {
      await finishing.get(this.key);
      const stored = await pluginPrivateState(this.target);
      this.version = stored.version;
      const copy = interrupted.get(this.key);
      this.recovered = copy?.revision === this.target.revision ? copy : undefined;
      return this.recovered ? { ...stored, unsaved: this.recovered.value } : stored;
    } finally {
      this.changing = false;
    }
  }

  async save(expected: string | null, value: string | null): Promise<ViewerPrivateState> {
    this.requireIdle();
    this.changing = true;
    const hadRead = this.version !== undefined;
    this.version = undefined;
    try {
      const stored = await savePluginPrivateState(this.target, expected, value);
      if (hadRead) this.version = stored.version;
      this.releaseRecovered();
      return stored;
    } finally {
      this.changing = false;
    }
  }

  private releaseRecovered() {
    if (this.recovered && interrupted.get(this.key) === this.recovered) interrupted.delete(this.key);
    this.recovered = undefined;
  }

  private requireIdle() {
    if (this.changing || this.current) throw new Error("Wait for the current operation to finish.");
  }

  // Each accepted message replaces only the pending full snapshot, never the
  // native write already running. Its immutable identity stays with this grant.
  autosave(value: string): Promise<{ version: string }> {
    if (this.version === undefined || this.changing) {
      return Promise.reject(new Error("Read the current private data before making changes."));
    }
    this.next = value;
    if (!this.current) {
      const work = this.flush(this.version);
      this.current = work;
      // A later read waits for completion, but receives its own read result
      // even when the prior window's write failed.
      const settle = () => {
        if (finishing.get(this.key) === barrier) finishing.delete(this.key);
      };
      const barrier = work.then(settle, settle);
      finishing.set(this.key, barrier);
    }
    return this.current;
  }

  private async flush(initial: string | null) {
    let version = initial;
    let writing: string | undefined;
    try {
      while (this.next !== undefined) {
        writing = this.next;
        this.next = undefined;
        const saved = await savePluginPrivateState(this.target, version, writing);
        if (!saved.version) throw new Error("The changes were not confirmed.");
        version = saved.version;
      }
      if (!version) throw new Error("No changes were saved.");
      this.version = version;
      this.releaseRecovered();
      return { version };
    } catch (error) {
      this.version = undefined;
      const value = this.next ?? writing;
      if (value !== undefined) {
        interrupted.delete(this.key);
        interrupted.set(this.key, { value, revision: this.target.revision });
        if (interrupted.size > recoveryLimit) {
          const oldest = interrupted.keys().next();
          if (!oldest.done) interrupted.delete(oldest.value);
        }
      }
      throw error;
    } finally {
      this.current = undefined;
      this.next = undefined;
    }
  }
}
